mod adjust;
mod animate;
mod audio;
mod basic;
mod curve;
mod input;
mod properties;
mod shader;
mod template;
mod text;
mod transition;

pub use curve::{active_curve_target, CurveTarget};

use crate::components::icons::Icon;
use crate::components::panel::{empty_state, panel_content, panel_footer, panel_tab, panel_tabs};
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::{Rona, RonaBody};
use rona_reel::ReelWorkspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Teks,
    Template,
    Dasar,
    Mask,
    Input,
    Adjust,
    Shader,
    Suara,
    Animasi,
    Properti,
}

impl InspectorTab {
    fn label(self) -> &'static str {
        match self {
            Self::Teks => "Teks",
            Self::Template => "Template",
            Self::Dasar => "Dasar",
            Self::Mask => "Mask",
            Self::Input => "Input",
            Self::Adjust => "Sesuaikan",
            Self::Shader => "Shader",
            Self::Suara => "Suara",
            Self::Animasi => "Animasi",
            Self::Properti => "Properti",
        }
    }

    fn icon(self, is_subtitle: bool) -> Icon {
        match self {
            Self::Teks => {
                if is_subtitle {
                    Icon::Captions
                } else {
                    Icon::Type
                }
            }
            Self::Template => Icon::LayoutTemplate,
            Self::Dasar => Icon::SlidersHorizontal,
            Self::Mask => Icon::CircleDashed,
            Self::Input => Icon::Settings,
            Self::Adjust => Icon::Palette,
            Self::Shader => Icon::Sparkles,
            Self::Suara => Icon::Volume2,
            Self::Animasi => Icon::CirclePlay,
            Self::Properti => Icon::Info,
        }
    }
}

pub fn panel_title_for_selection(
    workspace: &ReelWorkspace,
    ui_state: &ReelUiState,
) -> &'static str {
    if ui_state.keyframe_curve_mode {
        if let Some(target) = curve::active_curve_target(workspace) {
            return target.panel_title();
        }
    }
    let Some((t_idx, clip)) = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id))
    else {
        return "Properti";
    };

    if rona_reel::is_compound_clip(clip) {
        return "Compound Clip";
    }
    match &clip.body {
        RonaBody::Transition { .. } => "Transisi",
        RonaBody::Text(_) => {
            if rona_reel::is_caption_clip(clip) {
                "Subtitle"
            } else {
                "Teks"
            }
        }
        RonaBody::Image { .. } => "Foto",
        RonaBody::Audio { .. } => "Audio",
        RonaBody::Video { .. } => "Video",
        RonaBody::Adjustment => "Adjustment",
        RonaBody::ShaderEffect { .. } => "Efek Shader",
        _ => match workspace.track_kind_at(t_idx) {
            Some(rona_reel::TrackKind::Video) => "Video",
            Some(rona_reel::TrackKind::Audio) => "Audio",
            Some(rona_reel::TrackKind::Adjustment) => "Adjustment",
            _ => "Elemen",
        },
    }
}

fn tabs_for_clip(t_idx: usize, clip: &Rona) -> &'static [InspectorTab] {
    if rona_reel::is_compound_clip(clip) {
        return &[
            InspectorTab::Dasar,
            InspectorTab::Mask,
            InspectorTab::Adjust,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ];
    }
    match &clip.body {
        RonaBody::Text(_) => &[
            InspectorTab::Teks,
            InspectorTab::Template,
            InspectorTab::Dasar,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        RonaBody::Video { .. } => &[
            InspectorTab::Dasar,
            InspectorTab::Mask,
            InspectorTab::Adjust,
            InspectorTab::Suara,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        RonaBody::Image { .. } => &[
            InspectorTab::Dasar,
            InspectorTab::Mask,
            InspectorTab::Adjust,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        RonaBody::Audio { .. } => &[InspectorTab::Suara, InspectorTab::Properti],
        RonaBody::Adjustment => &[
            InspectorTab::Adjust,
            InspectorTab::Dasar,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        RonaBody::ShaderEffect { .. } => &[
            InspectorTab::Shader,
            InspectorTab::Dasar,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        RonaBody::Transition { .. } => &[],
        RonaBody::ComponentRef { .. } => &[
            InspectorTab::Dasar,
            InspectorTab::Mask,
            InspectorTab::Input,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        _ => match t_idx {
            1 => &[
                InspectorTab::Dasar,
                InspectorTab::Mask,
                InspectorTab::Adjust,
                InspectorTab::Suara,
                InspectorTab::Animasi,
                InspectorTab::Properti,
            ],
            2 => &[InspectorTab::Suara, InspectorTab::Properti],
            _ => &[
                InspectorTab::Dasar,
                InspectorTab::Mask,
                InspectorTab::Animasi,
                InspectorTab::Properti,
            ],
        },
    }
}

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let found = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id));

    if ui_state.keyframe_curve_mode {
        if let Some(target) = curve::active_curve_target(workspace) {
            curve::show(ui, ui_state, &target, actions);
            return;
        }
        ui_state.keyframe_curve_mode = false;
    }

    let Some((t_idx, clip)) = found else {
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                let avail_w = ui.available_width().max(180.0);
                empty_state(
                    ui,
                    avail_w,
                    "Belum Ada Klip Terpilih",
                    Some("Klik bar klip di timeline atau klik elemen/video di canvas untuk mengedit properti."),
                );
            });
        return;
    };

    let tabs = tabs_for_clip(t_idx, clip);
    if tabs.is_empty() {
        // Transisi: langsung tampilkan slider transisi datar memakai panel_content standar
        panel_content(ui, ("transition_inspector_scroll", clip.id), |ui, _avail_w| {
            transition::show(ui, t_idx, clip, actions);
        });
        return;
    }

    let tab_state_id = ui.scope_id().with(("inspector_tab", clip.id));
    let mut active_tab = ui
        .ctx()
        .data(|d| d.get_temp::<InspectorTab>(tab_state_id))
        .unwrap_or(tabs[0]);
    if !tabs.contains(&active_tab) {
        active_tab = tabs[0];
    }

    let is_subtitle = rona_reel::is_caption_clip(clip);
    panel_tabs(ui, ("inspector_tabs", clip.id), |ui| {
        for &tab in tabs {
            if panel_tab(ui, Some(tab.icon(is_subtitle)), tab.label(), active_tab == tab) {
                active_tab = tab;
                if tab == InspectorTab::Mask {
                    ui_state.mask_gizmo_active = true;
                    ui_state.monitor_gizmo_active = false;
                } else {
                    ui_state.mask_gizmo_active = false;
                }
            }
        }
    });
    ui.ctx()
        .data_mut(|d| d.insert_temp(tab_state_id, active_tab));

    // Footer tombol lebar khusus Subtitle di tab Teks & Simpan Preset di tab Properti
    if active_tab == InspectorTab::Teks && is_subtitle {
        panel_footer(ui, ("subtitle_apply_all_footer", clip.id), |ui| {
            if ui
                .add_sized(
                    Vec2::new(ui.available_width(), 32.0),
                    egui::Button::new(
                        RichText::new("Terapkan ke Semua Subtitle")
                            .size(12.0)
                            .strong()
                            .color(theme::PRIMARY_FOREGROUND),
                    )
                    .fill(theme::PRIMARY)
                    .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD)),
                )
                .clicked()
            {
                if let Some(cap_style) = text::caption_style_from_clip(clip, workspace) {
                    actions.restyle_all_subtitles = Some(cap_style);
                }
            }
        });
    } else if active_tab == InspectorTab::Properti {
        let is_compound = rona_reel::is_compound_clip(clip);
        let save_cat = match &clip.body {
            RonaBody::Text(_) => {
                if rona_reel::is_caption_clip(clip) {
                    Some(rona_files::UserTemplateCategory::Subtitle)
                } else {
                    Some(rona_files::UserTemplateCategory::Text)
                }
            }
            RonaBody::Adjustment => Some(rona_files::UserTemplateCategory::Adjustment),
            RonaBody::ComponentRef { .. } => Some(rona_files::UserTemplateCategory::Element),
            _ if is_compound => Some(rona_files::UserTemplateCategory::Element),
            _ => None,
        };
        panel_footer(ui, ("prop_save_preset_footer", clip.id), |ui| {
            let name_id = ui.scope_id().with(("prop_save_preset_name", clip.id));
            let mut preset_name = ui
                .ctx()
                .data(|d| d.get_temp::<String>(name_id).unwrap_or_else(|| clip.name.clone()));
            ui.add_enabled_ui(save_cat.is_some(), |ui| {
                ui.horizontal(|ui| {
                    let btn_w = 94.0_f32;
                    let input_w = (ui.available_width() - btn_w - 6.0).max(80.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut preset_name)
                            .desired_width(input_w)
                            .hint_text("Nama preset .rona..."),
                    );
                    if crate::components::button::primary_button(
                        ui,
                        "Simpan Preset",
                        crate::components::button::ButtonSize::Small,
                    )
                    .clicked()
                    {
                        if let Some(cat) = save_cat {
                            actions.push(crate::reel_command::ReelCommand::SaveClipAsTemplate {
                                track_idx: t_idx,
                                clip_id: clip.id,
                                name: preset_name.clone(),
                                category: cat,
                            });
                        }
                    }
                });
            });
            ui.ctx().data_mut(|d| d.insert_temp(name_id, preset_name));
        });
    }

    panel_content(ui, ("inspector_scroll", clip.id, active_tab as u8), |ui, avail_w| {
        match active_tab {
            InspectorTab::Teks => {
                text::show(ui, avail_w, t_idx, clip, workspace, actions);
            }
            InspectorTab::Template => {
                template::show(ui, avail_w, t_idx, clip, ui_state, workspace, actions);
            }
            InspectorTab::Dasar => {
                basic::show(ui, avail_w, t_idx, clip, workspace, ui_state, actions);
            }
            InspectorTab::Mask => {
                super::mask::show_mask_tab(ui, t_idx, clip, workspace, ui_state, actions);
            }
            InspectorTab::Input => {
                input::show(ui, avail_w, t_idx, clip, &ui_state.elements, actions);
            }
            InspectorTab::Adjust => {
                adjust::show(ui, avail_w, t_idx, clip, workspace, actions);
            }
            InspectorTab::Shader => {
                shader::show(ui, avail_w, t_idx, clip, actions);
            }
            InspectorTab::Suara => {
                audio::show(ui, avail_w, t_idx, clip, workspace, actions);
            }
            InspectorTab::Animasi => {
                animate::show(ui, avail_w, t_idx, clip, actions);
            }
            InspectorTab::Properti => {
                properties::show(ui, avail_w, t_idx, clip, ui_state, actions);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::panel::panel_right;

    #[test]
    fn right_panel_width_stays_fixed_across_all_tabs_and_curve_mode() {
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };

        let mut ws = ReelWorkspace::default();
        let mut clip = rona_core::Rona::new(
            rona_core::RonaKind::Clip,
            "Video Klip Dengan Nama Yang Cukup Panjang Sekali.mp4",
            rona_core::RonaBody::Video {
                asset_id: None,
                src: rona_core::Bindable::Static("test.mp4".to_string()),
                width: 1920.0,
                height: 1080.0,
                fit: rona_core::MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: false,
                freeze_frame: None,
                loop_media: false,
                reversed: false,
            },
        );
        clip.timing.duration = Some(10.0);
        clip.anim.keyframes.push(rona_core::Keyframe::at(0.0));
        clip.anim.keyframes.push(rona_core::Keyframe::at(2.0));
        let clip_id = clip.id;
        ws.root.children[1].children.push(clip);
        ws.selected_clip_id = Some(clip_id);

        let all_tabs = [
            InspectorTab::Dasar,
            InspectorTab::Mask,
            InspectorTab::Adjust,
            InspectorTab::Suara,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ];

        let mut ui_state = ReelUiState::default();
        for tab in all_tabs {
            for frame in 0..3 {
                let mut actions = ReelActions::default();
                let mut panel_w = 0.0_f32;
                let mut out = ctx.run_ui(raw_input.clone(), |ui| {
                    panel_right(ui, "reel_inspector_panel", "Video", 300.0, |ui| {
                        let tab_state_id = ui.scope_id().with(("inspector_tab", clip_id));
                        ui.ctx().data_mut(|d| d.insert_temp(tab_state_id, tab));
                        show(ui, &mut ui_state, &ws, &mut actions);
                        panel_w = ui.max_rect().width();
                    });
                });
                out.textures_delta.clear();
                if frame == 2 {
                    assert!(
                        (panel_w - 300.0).abs() < 0.5,
                        "tab {:?} mengubah lebar panel kanan menjadi {}",
                        tab,
                        panel_w
                    );
                }
            }
        }

        // Verifikasi klip Teks (tanpa tab Mask, memakai tab Teks + Template)
        let text_clip = rona_core::Rona::new(
            rona_core::RonaKind::Element,
            "Judul",
            rona_core::RonaBody::Text(rona_core::TextDoc::plain("Halo Dunia")),
        );
        let text_id = text_clip.id;
        assert!(!tabs_for_clip(0, &text_clip).contains(&InspectorTab::Mask));
        assert!(tabs_for_clip(0, &text_clip).contains(&InspectorTab::Teks));
        assert!(tabs_for_clip(0, &text_clip).contains(&InspectorTab::Template));
        ws.root.children[0].children.push(text_clip);
        ws.selected_clip_id = Some(text_id);

        for tab in [InspectorTab::Teks, InspectorTab::Template, InspectorTab::Dasar] {
            for frame in 0..3 {
                let mut actions = ReelActions::default();
                let mut panel_w = 0.0_f32;
                let mut out = ctx.run_ui(raw_input.clone(), |ui| {
                    panel_right(ui, "reel_inspector_panel", "Teks", 300.0, |ui| {
                        let tab_state_id = ui.scope_id().with(("inspector_tab", text_id));
                        ui.ctx().data_mut(|d| d.insert_temp(tab_state_id, tab));
                        show(ui, &mut ui_state, &ws, &mut actions);
                        panel_w = ui.max_rect().width();
                    });
                });
                out.textures_delta.clear();
                if frame == 2 {
                    assert!(
                        (panel_w - 300.0).abs() < 0.5,
                        "tab teks {:?} mengubah lebar panel kanan menjadi {}",
                        tab,
                        panel_w
                    );
                }
            }
        }

        // Verifikasi mode Kurva Keyframe juga tetap tepat 300px
        ws.selected_clip_id = Some(clip_id);
        ui_state.keyframe_curve_mode = true;
        for frame in 0..3 {
            let mut actions = ReelActions::default();
            let mut panel_w = 0.0_f32;
            let mut out = ctx.run_ui(raw_input.clone(), |ui| {
                let title = panel_title_for_selection(&ws, &ui_state);
                assert_eq!(title, "Kurva Keyframe");
                panel_right(ui, "reel_inspector_panel", title, 300.0, |ui| {
                    show(ui, &mut ui_state, &ws, &mut actions);
                    panel_w = ui.max_rect().width();
                });
            });
            out.textures_delta.clear();
            if frame == 2 {
                assert!(
                    (panel_w - 300.0).abs() < 0.5,
                    "mode Kurva Keyframe mengubah lebar panel kanan menjadi {}",
                    panel_w
                );
            }
        }
    }
}
