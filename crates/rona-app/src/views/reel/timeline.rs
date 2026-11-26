use crate::components::button::{icon_button, icon_text_button};
use crate::components::icons::Icon;
use crate::state::{MediaItemUi, ReelActions, ReelUiState};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_reel::ReelWorkspace;
use std::collections::HashMap;
use uuid::Uuid;

const TRACK_HEADER_W: f32 = 80.0;
const RULER_H: f32 = 24.0;
const TOOLBAR_H: f32 = 38.0;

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
}

struct TrackLayout {
    label: &'static str,
    icon: Icon,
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

fn compute_track_layouts(workspace: &ReelWorkspace) -> [TrackLayout; 3] {
    let specs = [
        ("Elemen", Icon::Shapes, 0usize, 32.0_f32, true),
        ("Video", Icon::Film, 1usize, 48.0_f32, false),
        ("Audio", Icon::Music, 2usize, 34.0_f32, true),
    ];

    specs.map(|(label, icon, track_idx, lane_h, stackable)| {
        let mut clip_lanes = HashMap::new();
        let mut lane_count = 1usize;

        if let Some(track) = workspace.timeline.tracks.get(track_idx) {
            if stackable {
                let mut sorted: Vec<_> = track.clips.iter().collect();
                sorted.sort_by(|a, b| {
                    a.start_time
                        .partial_cmp(&b.start_time)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let mut lane_ends: Vec<f64> = Vec::new();
                for clip in sorted {
                    let avail_lane = lane_ends
                        .iter()
                        .position(|&end| end <= clip.start_time + 1e-6);
                    let lane = match avail_lane {
                        Some(idx) => {
                            lane_ends[idx] = clip.start_time + clip.duration;
                            idx
                        }
                        None => {
                            lane_ends.push(clip.start_time + clip.duration);
                            lane_ends.len() - 1
                        }
                    };
                    clip_lanes.insert(clip.id, lane);
                }
                lane_count = lane_ends.len().max(1);
            } else {
                for clip in &track.clips {
                    clip_lanes.insert(clip.id, 0);
                }
            }
        }

        TrackLayout {
            label,
            icon,
            track_idx,
            lane_h,
            lane_count,
            clip_lanes,
        }
    })
}

/// Menghitung tinggi konten timeline sebenarnya agar batas atas resize mentok di tinggi konten.
pub fn content_height(workspace: &ReelWorkspace) -> f32 {
    let layouts = compute_track_layouts(workspace);
    let tracks_h: f32 = layouts.iter().map(TrackLayout::total_height).sum();
    TOOLBAR_H + RULER_H + tracks_h + 14.0
}

pub fn show(
    ui: &mut egui::Ui,
    is_mobile: bool,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    if !ui.ctx().wants_keyboard_input() {
        if ui.input(|i| i.key_pressed(egui::Key::Space)) {
            actions.toggle_play = true;
        }
        if workspace.selected_clip_id.is_some()
            && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
        {
            actions.remove_clip = true;
        }
    }

    let selected_clip = workspace.selected_clip_id.and_then(|id| {
        workspace
            .timeline
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.id == id)
    });
    let can_split = selected_clip.is_some_and(|c| {
        workspace.current_time > c.start_time + 0.05
            && workspace.current_time < c.start_time + c.duration - 0.05
    });
    let has_selected = selected_clip.is_some();
    let can_keyframe = selected_clip.is_some_and(|c| c.contains_time(workspace.current_time));
    let has_kf_here = selected_clip.is_some_and(|c| {
        c.contains_time(workspace.current_time)
            && c.has_keyframe_near((workspace.current_time - c.start_time).max(0.0))
    });

    let total_clips: usize = workspace.timeline.tracks.iter().map(|t| t.clips.len()).sum();
    let duration = workspace.timeline.duration.max(10.0);

    // 1. Toolbar Kontrol Klip & Zoom
    egui::Frame::NONE
        .fill(theme::SIDEBAR)
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(can_split, |ui| {
                    let resp = if is_mobile {
                        icon_button(ui, Icon::Scissors, false, "Pisah klip pada playhead")
                    } else {
                        icon_text_button(ui, Icon::Scissors, "Pisah", false)
                            .on_hover_text("Pisah klip pada playhead")
                    };
                    if resp.clicked() {
                        actions.split_clip = true;
                    }
                });
                ui.add_enabled_ui(has_selected, |ui| {
                    let dup_resp = if is_mobile {
                        icon_button(ui, Icon::Copy, false, "Gandakan klip")
                    } else {
                        icon_text_button(ui, Icon::Copy, "Gandakan", false)
                            .on_hover_text("Gandakan klip terpilih")
                    };
                    if dup_resp.clicked() {
                        actions.duplicate_clip = true;
                    }

                    let del_resp = if is_mobile {
                        icon_button(ui, Icon::Trash, false, "Hapus klip (Del)")
                    } else {
                        icon_text_button(ui, Icon::Trash, "Hapus", false)
                            .on_hover_text("Hapus klip terpilih (Del)")
                    };
                    if del_resp.clicked() {
                        actions.remove_clip = true;
                    }
                });

                ui.add_enabled_ui(can_keyframe, |ui| {
                    let kf_label = if has_kf_here { "◆ Hapus KF" } else { "◆ Keyframe" };
                    let kf_btn = egui::Button::new(
                        RichText::new(if is_mobile { "◆" } else { kf_label })
                            .size(11.5)
                            .color(if has_kf_here {
                                Color32::from_rgb(0xfb, 0xbf, 0x24)
                            } else {
                                theme::FOREGROUND
                            }),
                    )
                    .fill(if has_kf_here {
                        Color32::from_rgba_unmultiplied(251, 191, 36, 32)
                    } else {
                        theme::CARD
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if has_kf_here {
                            Color32::from_rgb(0xfb, 0xbf, 0x24)
                        } else {
                            theme::BORDER
                        },
                    ))
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM));
                    if ui
                        .add(kf_btn)
                        .on_hover_text("Tambah / hapus keyframe pada playhead")
                        .clicked()
                    {
                        actions.toggle_keyframe = true;
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_zoom_btn(ui, "+", "Perbesar timeline").clicked() {
                        ui_state.timeline_px_per_sec =
                            (ui_state.timeline_px_per_sec * 1.25).min(200.0);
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
                    if small_zoom_btn(ui, "−", "Perkecil timeline").clicked() {
                        ui_state.timeline_px_per_sec =
                            (ui_state.timeline_px_per_sec / 1.25).max(20.0);
                    }

                    if !is_mobile {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!("{} klip", total_clips))
                                .size(11.5)
                                .color(theme::MUTED_FOREGROUND),
                        );
                    }
                });
            });
        });

    let sep_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [sep_rect.left_top(), sep_rect.right_top()],
        Stroke::new(1.0, theme::BORDER),
    );
    ui.spacing_mut().item_spacing.y = 0.0;

    let avail_w = ui.available_width();
    let avail_lane_w = (avail_w - TRACK_HEADER_W).max(120.0);
    let zoom = ui_state.timeline_px_per_sec;
    let content_w = ((duration as f32 + 2.0) * zoom).max(avail_lane_w);
    let step_sec = (48.0 / zoom).ceil().max(1.0);

    let track_layouts = compute_track_layouts(workspace);

    let scroll_x_id = ui.id().with("timeline_scroll_x");
    let scroll_x = ui.ctx().data_mut(|d| d.get_temp::<f32>(scroll_x_id).unwrap_or(0.0));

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
    let mut t = 0.0_f32;
    while t <= max_sec {
        let x = ruler_view_rect.min.x + t * zoom - scroll_x;
        if x >= ruler_view_rect.min.x - 40.0 && x <= ruler_view_rect.max.x + 40.0 {
            rp.line_segment(
                [
                    egui::pos2(x, ruler_view_rect.max.y - 7.0),
                    egui::pos2(x, ruler_view_rect.max.y),
                ],
                Stroke::new(1.0, theme::BORDER_HOVER),
            );
            rp.text(
                egui::pos2(x + 4.0, ruler_view_rect.min.y + 4.0),
                egui::Align2::LEFT_TOP,
                format!("{:.0}s", t),
                egui::FontId::proportional(10.5),
                theme::MUTED_FOREGROUND,
            );
        }
        t += step_sec;
    }

    let ruler_ph_x = ruler_view_rect.min.x + workspace.current_time as f32 * zoom - scroll_x;
    if ruler_ph_x >= ruler_view_rect.min.x && ruler_ph_x <= ruler_view_rect.max.x {
        rp.line_segment(
            [
                egui::pos2(ruler_ph_x, ruler_view_rect.min.y),
                egui::pos2(ruler_ph_x, ruler_view_rect.max.y),
            ],
            Stroke::new(1.5, theme::PRIMARY),
        );
        rp.circle_filled(
            egui::pos2(ruler_ph_x, ruler_view_rect.min.y + 5.0),
            4.0,
            theme::REEL_INK,
        );
    }

    let ruler_resp = ui.interact(
        ruler_view_rect,
        ui.id().with("pinned_ruler"),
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
                        hp.rect_filled(h_rect, CornerRadius::ZERO, theme::SIDEBAR);
                        hp.line_segment(
                            [h_rect.right_top(), h_rect.right_bottom()],
                            Stroke::new(1.0, theme::BORDER),
                        );
                        hp.line_segment(
                            [h_rect.left_bottom(), h_rect.right_bottom()],
                            Stroke::new(1.0, Color32::from_rgb(0x1a, 0x1a, 0x22)),
                        );
                        tl.icon.image(13.0, theme::MUTED_FOREGROUND).paint_at(
                            ui,
                            egui::Rect::from_center_size(
                                egui::pos2(h_rect.min.x + 16.0, h_rect.min.y + tl.lane_h * 0.5),
                                Vec2::splat(13.0),
                            ),
                        );
                        hp.text(
                            egui::pos2(h_rect.min.x + 28.0, h_rect.min.y + tl.lane_h * 0.5),
                            egui::Align2::LEFT_CENTER,
                            tl.label,
                            egui::FontId::proportional(11.0),
                            theme::MUTED_FOREGROUND,
                        );
                    }
                });

                // Kolom Kanan: ScrollArea horizontal
                let h_scroll_out = egui::ScrollArea::horizontal()
                    .id_salt("timeline_lanes_scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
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

                                let mut gt = step_sec;
                                while gt <= max_sec {
                                    let gx = lane_rect.min.x + gt * zoom;
                                    lp.line_segment(
                                        [
                                            egui::pos2(gx, lane_rect.min.y),
                                            egui::pos2(gx, lane_rect.max.y),
                                        ],
                                        Stroke::new(1.0, Color32::from_rgb(0x16, 0x16, 0x1d)),
                                    );
                                    gt += step_sec;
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
                                    &ui_state.media_items,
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
                            let last_snap_id = ui.id().with("last_snap_t");
                            if let Some(st) = snap_guide_time {
                                ui.ctx().data_mut(|d| d.insert_temp(last_snap_id, st));
                            }
                            let snap_alpha = ui.ctx().animate_bool_with_time(
                                ui.id().with("snap_guide_alpha"),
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
                                let ph_x = lanes_left + workspace.current_time as f32 * zoom;
                                ui.painter().line_segment(
                                    [egui::pos2(ph_x, top_y), egui::pos2(ph_x, lanes_bottom)],
                                    Stroke::new(1.5, theme::PRIMARY),
                                );
                            }
                        });
                    });

                ui.ctx()
                    .data_mut(|d| d.insert_temp(scroll_x_id, h_scroll_out.state.offset.x));
            });
        });
}

fn small_zoom_btn(ui: &mut egui::Ui, text: &str, tooltip: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.5).color(theme::FOREGROUND))
            .fill(theme::CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .min_size(Vec2::new(24.0, 22.0))
            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
    )
    .on_hover_text(tooltip)
}

#[allow(clippy::too_many_arguments)]
fn draw_track_clips(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    lane_rect: egui::Rect,
    tl: &TrackLayout,
    zoom: f32,
    media_items: &[MediaItemUi],
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
    snap_guide_time: &mut Option<f64>,
) {
    let t_idx = tl.track_idx;
    let Some(track) = workspace.timeline.tracks.get(t_idx) else {
        return;
    };

    let drag_id = ui.id().with("active_clip_drag");
    let mut active_drag = ui.ctx().data_mut(|d| d.get_temp::<ClipDragState>(drag_id));

    let snap_threshold_sec = (10.0 / zoom) as f64;

    // Daftarkan interaksi background SEBELUM klip agar bar klip tetap berada di lapisan paling atas (hit-test)
    let bg_resp = ui.interact(
        lane_rect,
        ui.id().with(("track_bg_blur", tl.track_idx)),
        egui::Sense::click(),
    );
    if bg_resp.clicked() {
        actions.deselect_clip = true;
    }

    for (c_idx, clip) in track.clips.iter().enumerate() {
        // Kumpulkan snap points dari SEMUA track (Elemen, Video, Audio), kecuali klip yang sedang di-drag
        let mut snap_points = vec![0.0_f64, workspace.current_time];
        for t in &workspace.timeline.tracks {
            for c in &t.clips {
                if c.id != clip.id {
                    snap_points.push(c.start_time);
                    snap_points.push(c.start_time + c.duration);
                }
            }
        }
        let lane_idx = tl.clip_lanes.get(&clip.id).copied().unwrap_or(0);
        let lane_top = lane_rect.min.y + lane_idx as f32 * tl.lane_h;

        let x0 = lane_rect.min.x + clip.start_time as f32 * zoom + 1.0;
        let w = (clip.duration as f32 * zoom - 2.0).max(20.0);

        let clip_rect = egui::Rect::from_min_size(
            egui::pos2(x0, lane_top + 4.0),
            Vec2::new(w, tl.lane_h - 8.0),
        );

        let is_selected = workspace.selected_clip_id == Some(clip.id);
        let (clip_bg, clip_ink) = match t_idx {
            0 => (theme::FORMA_SURFACE, theme::FORMA_INK),
            2 => (theme::STILL_SURFACE, theme::STILL_INK),
            _ => (theme::REEL_SURFACE, theme::REEL_INK),
        };

        painter.rect_filled(clip_rect, CornerRadius::same(theme::RADIUS_SM), clip_bg);

        let media_info = clip
            .asset_id
            .and_then(|id| media_items.iter().find(|m| m.id == id));

        if t_idx == 1 {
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
            if !info.peaks.is_empty() && (t_idx == 1 || t_idx == 2) {
                let is_audio_track = t_idx == 2;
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
                let muted = clip.volume <= 0.01;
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
                } else if t_idx == 2 {
                    theme::STILL_INK
                } else {
                    theme::REEL_INK
                };

                let total_peaks = info.peaks.len();
                let dur = info.duration_secs.max(0.1);
                let mut x = 0.0_f32;
                while x < wave_rect.width() {
                    let src_t = clip.in_point + (x as f64 / zoom as f64) * clip.speed;
                    let norm = (src_t / dur).clamp(0.0, 0.999);
                    let idx = ((norm * total_peaks as f64) as usize).min(total_peaks - 1);
                    let amp = (info.peaks[idx] * clip.volume).sqrt().clamp(0.08, 1.0);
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

        let left_resp = ui.interact(
            left_handle,
            ui.id().with(("trim_l", t_idx, clip.id)),
            egui::Sense::drag(),
        );
        let right_resp = ui.interact(
            right_handle,
            ui.id().with(("trim_r", t_idx, clip.id)),
            egui::Sense::drag(),
        );
        let body_resp = ui.interact(
            body_rect,
            ui.id().with(("clip_body", t_idx, clip.id)),
            egui::Sense::click_and_drag(),
        );

        // Gambar & daftarkan interaksi keyframe SETELAH body_resp agar diamond di lapisan paling atas (bisa di-drag)
        let mut kf_hovered = false;
        if !clip.keyframes.is_empty() {
            let ky = clip_rect.center().y;
            for (kf_idx, kf) in clip.keyframes.iter().enumerate() {
                let kx = (clip_rect.min.x + (kf.time as f32 * zoom))
                    .clamp(clip_rect.min.x + 5.0, clip_rect.max.x - 5.0);
                let kc = egui::pos2(kx, ky);
                let kf_rect = egui::Rect::from_center_size(kc, Vec2::splat(16.0));
                let kf_resp = ui.interact(
                    kf_rect,
                    ui.id().with(("kf", clip.id, kf_idx)),
                    egui::Sense::click_and_drag(),
                );
                let is_active_kf =
                    (workspace.current_time - (clip.start_time + kf.time)).abs() <= 0.05;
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
                            .clamp(0.0, clip.duration as f32) as f64;
                        actions.move_keyframe = Some((t_idx, clip.id, kf_idx, new_local_t));
                    }
                } else if kf_resp.clicked() {
                    actions.seek_to = Some(clip.start_time + kf.time);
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
            format!("{} ({:.1}s)", clip.name, clip.duration)
        } else {
            clip.name.clone()
        };
        let clip_text_rect = clip_rect.shrink2(egui::vec2(8.0, 2.0));
        let tp = ui.painter_at(clip_text_rect);
        tp.text(
            egui::pos2(clip_text_rect.min.x, clip_text_rect.center().y),
            egui::Align2::LEFT_CENTER,
            label_text,
            egui::FontId::proportional(11.0),
            Color32::WHITE,
        );

        if body_resp.clicked() {
            actions.select_clip = Some((t_idx, c_idx, clip.id));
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

        if let Some(kind) = started_kind {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                actions.select_clip = Some((t_idx, c_idx, clip.id));
                active_drag = Some(ClipDragState {
                    track_idx: t_idx,
                    clip_id: clip.id,
                    kind,
                    start_pointer_x: pos.x,
                    orig_start_time: clip.start_time,
                    orig_duration: clip.duration,
                    orig_in_point: clip.in_point,
                    speed: clip.speed,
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
