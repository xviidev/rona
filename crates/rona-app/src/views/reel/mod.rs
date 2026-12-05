mod dock;
mod header;
mod monitor;
mod panels;
mod timeline;
mod tool_panel;

use crate::components::panel::panel_right;
use crate::reel_command::ReelCommand;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::Margin;
use rona_reel::ReelWorkspace;

/// Tangani shortcut keyboard Pro-NLE untuk ruang kerja Reel.
/// Dipanggil hanya saat tidak ada field teks `egui` yang sedang aktif.
fn handle_reel_shortcuts(
    ui: &egui::Ui,
    ui_state: &ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }

    let fps = workspace.fps().max(1) as f64;
    let max_time = workspace.duration().max(workspace.current_time);

    let (
        undo,
        redo,
        toggle_k,
        shuttle_j,
        shuttle_l,
        nudge_left,
        nudge_right,
        home,
        end,
        split,
        duplicate,
        compound,
        ungroup,
        shift_held,
    ) = ui.ctx().input(|i| {
        let cmd = i.modifiers.command;
        let alt = i.modifiers.alt;
        let shift = i.modifiers.shift;
        let bare = !cmd && !alt && !shift;
        let no_cmd_alt = !cmd && !alt;

        (
            cmd && !shift && !alt && i.key_pressed(egui::Key::Z),
            cmd && !alt
                && (i.key_pressed(egui::Key::Y) || (shift && i.key_pressed(egui::Key::Z))),
            bare && i.key_pressed(egui::Key::K),
            no_cmd_alt && i.key_pressed(egui::Key::J),
            no_cmd_alt && i.key_pressed(egui::Key::L),
            no_cmd_alt && i.key_pressed(egui::Key::ArrowLeft),
            no_cmd_alt && i.key_pressed(egui::Key::ArrowRight),
            no_cmd_alt && i.key_pressed(egui::Key::Home),
            no_cmd_alt && i.key_pressed(egui::Key::End),
            (bare && i.key_pressed(egui::Key::S))
                || (cmd && !shift && !alt && i.key_pressed(egui::Key::B)),
            cmd && !shift && !alt && i.key_pressed(egui::Key::D),
            cmd && !shift && !alt && i.key_pressed(egui::Key::G),
            cmd && shift && !alt && i.key_pressed(egui::Key::G),
            shift,
        )
    });

    if undo {
        actions.push(ReelCommand::Undo);
    }
    if redo {
        actions.push(ReelCommand::Redo);
    }
    if toggle_k {
        actions.push(ReelCommand::TogglePlay);
    }
    if shuttle_j {
        let step = if shift_held { 5.0 / fps } else { 1.0 };
        actions.push(ReelCommand::SeekTo((workspace.current_time - step).max(0.0)));
    }
    if shuttle_l {
        let step = if shift_held { 5.0 / fps } else { 1.0 };
        actions.push(ReelCommand::SeekTo(
            (workspace.current_time + step).min(max_time),
        ));
    }
    if nudge_left {
        let step = if shift_held { 10.0 / fps } else { 1.0 / fps };
        actions.push(ReelCommand::SeekTo((workspace.current_time - step).max(0.0)));
    }
    if nudge_right {
        let step = if shift_held { 10.0 / fps } else { 1.0 / fps };
        actions.push(ReelCommand::SeekTo(
            (workspace.current_time + step).min(max_time),
        ));
    }
    if home {
        actions.push(ReelCommand::SkipStart);
    }
    if end {
        actions.push(ReelCommand::SkipEnd);
    }
    if split && workspace.selected_clip_id.is_some() {
        actions.push(ReelCommand::SplitClip);
    }
    if duplicate && workspace.selected_clip_id.is_some() {
        actions.push(ReelCommand::DuplicateClip);
    }
    if compound {
        let mut compound_ids: Vec<uuid::Uuid> = ui_state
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
        if !compound_ids.is_empty() {
            actions.push(ReelCommand::CreateCompoundClip {
                clip_ids: compound_ids,
                name: "Compound Clip".to_string(),
            });
        }
    }
    if ungroup {
        if let Some(sel_id) = workspace.selected_clip_id {
            if let Some((track_idx, clip)) = workspace.find_clip(sel_id) {
                if rona_reel::is_compound_clip(clip) {
                    actions.push(ReelCommand::UngroupCompoundClip {
                        track_idx,
                        clip_id: clip.id,
                    });
                }
            }
        }
    }
}

fn editor_mode_switch(ui: &mut egui::Ui, mode: &mut crate::state::EditorMode) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (target, lbl) in [
                    (crate::state::EditorMode::Normal, "Normal"),
                    (crate::state::EditorMode::Advanced, "Advanced"),
                ] {
                    let active = *mode == target;
                    let resp = ui.add(
                        egui::Button::new(
                            egui::RichText::new(lbl).size(11.0).color(if active {
                                theme::FOREGROUND
                            } else {
                                theme::MUTED_FOREGROUND
                            }),
                        )
                        .fill(if active {
                            theme::CARD_HOVER
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(egui::CornerRadius::same(4))
                        .min_size(egui::Vec2::new(58.0, 22.0)),
                    );
                    if resp.clicked() && !active {
                        *mode = target;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn show(
    ui: &mut egui::Ui,
    _project_title: &str,
    status_text: &str,
    export_status: &str,
    is_exporting: bool,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    preview_texture: Option<&egui::TextureHandle>,
    preview_prev_texture: Option<&egui::TextureHandle>,
    preview_bg_texture: Option<&egui::TextureHandle>,
    current_path: Option<&std::path::Path>,
    projects: &crate::recent_projects::ProjectLibraryState,
) -> ReelActions {
    let mut actions = ReelActions::default();

    handle_reel_shortcuts(ui, ui_state, workspace, &mut actions);

    if ui_state.preview_fullscreen {
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            ui_state.preview_fullscreen = false;
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::CANVAS)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| {
                monitor::show(
                    ui,
                    ui_state,
                    workspace,
                    preview_texture,
                    preview_prev_texture,
                    preview_bg_texture,
                    &mut actions,
                );
            });
        return actions;
    }

    // 1. Header Commandbar
    header::show(ui, workspace, status_text, export_status, is_exporting, ui_state, &mut actions);

    // 2. Dock Rail & Left Tool Panel mentok sampai bawah
    dock::show(ui, ui_state);
    if ui_state.tool_panel_open {
        tool_panel::show(ui, ui_state, workspace, current_path, projects, &mut actions);
    }

    // 3. Timeline penuh di bagian bawah (sebelum Right Panel agar Right Panel berhenti di atas Timeline)
    let max_tl_h = timeline::content_height(ui.ctx(), ui_state, workspace).max(160.0);
    let default_tl_h = max_tl_h.min(220.0);
    if ui_state.editor_mode == crate::state::EditorMode::Advanced {
        let tl_resp = egui::Panel::bottom("reel_timeline")
            .default_size(default_tl_h)
            .size_range(130.0..=max_tl_h)
            .resizable(true)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::SIDEBAR).inner_margin(Margin::same(0)))
            .show(ui, |ui| {
                timeline::show(ui, ui_state, workspace, &mut actions);
            });
        theme::draw_panel_border(ui.ctx(), &tl_resp.response, theme::EdgeSide::Top);

        // 4. Right Inspector Panel (berhenti tepat di atas bar timeline, judul sesuai tipe bar aktif)
        let inspector_title = panels::clip::panel_title_for_selection(workspace, ui_state);
        panel_right(ui, "reel_inspector_panel", inspector_title, 300.0, |ui| {
            panels::clip::show(ui, ui_state, workspace, &mut actions);
        });
    }

    // 5. Center Monitor
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(theme::CANVAS)
                .inner_margin(Margin::same(0)),
        )
        .show(ui, |ui| {
            monitor::show(
                ui,
                ui_state,
                workspace,
                preview_texture,
                preview_prev_texture,
                preview_bg_texture,
                &mut actions,
            );
        });

    // 6. Pop-up / Modal Ekspor Video (opsi ekspor + loading tipis + tombol Batal)
    panels::export::show_modal(ui.ctx(), ui_state, workspace, is_exporting, &mut actions);

    actions
}
