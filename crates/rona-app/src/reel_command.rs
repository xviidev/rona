use std::path::PathBuf;

use uuid::Uuid;

use crate::state::{ClipMaskParams, MaskShapeKind, ReelActions};

/// Perintah terstruktur (Command Pattern) untuk seluruh mutasi dan aksi pada editor Reel.
///
/// Seluruh interaksi UI (panel, timeline, monitor, shortcut, maupun MCP/AI di masa depan)
/// dikonversi menjadi antrean `Vec<ReelCommand>` yang dieksekusi secara terpusat di
/// `RonaApp::execute_reel_command`, sehingga pencatatan Undo/Redo (termasuk coalescing
/// untuk aksi slider/drag kontinu) dijamin konsisten tanpa terlewat.
#[derive(Debug, Clone)]
pub enum ReelCommand {
    // ── Riwayat & Navigasi ────────────────────────────────────────────────
    GoHome,
    Undo,
    Redo,
    ExportVideo,
    CancelExport,
    SaveProjectRona,
    SaveProjectRonaAs,
    SaveProjectRonaUniversal,
    OpenProjectRonaDialog,
    RenameProject(String),
    RefreshProjects,
    OpenProjectRona(PathBuf),
    NewProject,

    // ── Media & Pustaka Elemen ────────────────────────────────────────────
    ImportMedia,
    PasteMedia,
    RefreshElements,
    ImportElementRnef,
    RemoveMediaAsset(Uuid),
    AddElement(Uuid),
    AddClipAsset(Uuid),

    // ── Pemutaran & Seleksi ───────────────────────────────────────────────
    TogglePlay,
    SkipStart,
    SkipEnd,
    ToggleLoop,
    SeekTo(f64),
    SelectClip {
        track_idx: usize,
        clip_idx: usize,
        clip_id: Uuid,
    },
    DeselectClip,

    // ── Operasi Klip Timeline ─────────────────────────────────────────────
    SplitClip,
    DuplicateClip,
    RemoveClip,
    MoveClip {
        track_idx: usize,
        clip_id: Uuid,
        new_start: f64,
    },
    ReorderVideoClip {
        clip_id: Uuid,
        target_idx: usize,
    },
    TrimClip {
        track_idx: usize,
        clip_id: Uuid,
        new_start: f64,
        new_dur: f64,
        new_in: f64,
    },

    // ── Transformasi, Properti & Keyframe ─────────────────────────────────
    TransformClip {
        track_idx: usize,
        clip_id: Uuid,
        scale: f32,
        pos_x: f32,
        pos_y: f32,
    },
    UpdateClipProps {
        track_idx: usize,
        clip_id: Uuid,
        scale: f32,
        pos_x: f32,
        pos_y: f32,
        opacity: f32,
        volume: f32,
        speed: f64,
    },
    SetClipInput {
        track_idx: usize,
        clip_id: Uuid,
        key: String,
        val: serde_json::Value,
    },
    ToggleKeyframe,
    TogglePropKeyframe {
        track_idx: usize,
        clip_id: Uuid,
        prop: rona_core::AnimProp,
        value: f32,
    },
    ToggleMaskPropKeyframe {
        track_idx: usize,
        clip_id: Uuid,
        mask_node_id: Uuid,
        prop: rona_core::AnimProp,
        value: f32,
    },
    MoveKeyframe {
        track_idx: usize,
        clip_id: Uuid,
        kf_idx: usize,
        new_local_time: f64,
    },
    SetKeyframeEasing {
        track_idx: usize,
        clip_id: Uuid,
        kf_time: f64,
        easing: rona_core::EasingKind,
    },
    ToggleClipFlags {
        track_idx: usize,
        clip_id: Uuid,
        muted: bool,
        reversed: bool,
    },
    SetClipRotation {
        track_idx: usize,
        clip_id: Uuid,
        rot_deg: f32,
    },
    SetClipPlacement {
        track_idx: usize,
        clip_id: Uuid,
        placement: rona_core::RonaPlacement,
    },
    SetClipStyleProps {
        track_idx: usize,
        clip_id: Uuid,
        opacity: f32,
        blend_mode: rona_core::BlendMode,
        corner_radius: [f32; 4],
        crop: Option<rona_core::CropRect>,
    },
    SetClipColorAdjust {
        track_idx: usize,
        clip_id: Uuid,
        adjust: rona_core::ColorAdjust,
    },
    SetClipChromaKey {
        track_idx: usize,
        clip_id: Uuid,
        chroma_key: Option<(String, f32, f32, f32)>,
    },
    SetClipFxFilters {
        track_idx: usize,
        clip_id: Uuid,
        filters: Vec<rona_core::FilterEffect>,
    },
    SetClipDropShadow {
        track_idx: usize,
        clip_id: Uuid,
        enabled: bool,
    },
    SetClipShadowsStroke {
        track_idx: usize,
        clip_id: Uuid,
        drop_shadow: Option<rona_core::DropShadow>,
        inner_shadow: Option<rona_core::InnerShadow>,
        stroke: Option<rona_core::StrokeSpec>,
    },
    SetClipBlur {
        track_idx: usize,
        clip_id: Uuid,
        blur_radius: f32,
    },
    SetClipMask(ClipMaskParams),
    AddClipMask {
        track_idx: usize,
        clip_id: Uuid,
        shape: MaskShapeKind,
    },
    RemoveClipMask {
        track_idx: usize,
        clip_id: Uuid,
        mask_id: Uuid,
    },
    SetCanvasBackground(Option<rona_core::CanvasBackground>),
    SetClipMeta {
        track_idx: usize,
        clip_id: Uuid,
        name: String,
        visible: bool,
        locked: bool,
        solo: bool,
        media_fit: Option<rona_core::MediaFit>,
        loop_media: Option<bool>,
    },
    SetClipMotion {
        track_idx: usize,
        clip_id: Uuid,
        in_preset: Option<rona_core::MotionPreset>,
        out_preset: Option<rona_core::MotionPreset>,
        loop_preset: Option<rona_core::MotionPreset>,
    },

    // ── Teks, Template & Subtitle ─────────────────────────────────────────
    AddTextPreset(rona_core::RonaPackage),
    ApplyTextTemplate {
        track_idx: usize,
        clip_id: Uuid,
        pkg: rona_core::RonaPackage,
    },
    UpdateTextClip {
        track_idx: usize,
        clip_id: Uuid,
        text: String,
        body: rona_core::RonaBody,
    },
    GenerateSubtitles {
        input: String,
        start_sec: f64,
        dur_sec: f64,
        max_words: usize,
        style: rona_core::CaptionStyle,
        replace_existing: bool,
    },
    ImportSrtFile {
        max_words: usize,
        style: rona_core::CaptionStyle,
        replace_existing: bool,
    },
    ExportSrtFile,
    SetProjectScript(Option<String>),
    RunScriptInit,
    SetProjectInput(String, serde_json::Value),
    RestyleAllSubtitles(rona_core::CaptionStyle),

    // ── Transisi, Audio & Pengaturan Dokumen ──────────────────────────────
    OpenTransitionBoundary {
        left_clip_id: Uuid,
        right_clip_id: Uuid,
        boundary_time: f64,
        existing_transition_id: Option<Uuid>,
    },
    AddTransitionClip {
        name: String,
        kind: rona_core::TransitionKind,
        duration: f64,
        direction_deg: f32,
        easing: rona_core::EasingKind,
    },
    UpdateTransitionClip {
        track_idx: usize,
        clip_id: Uuid,
        kind: rona_core::TransitionKind,
        duration: f64,
        direction_deg: f32,
        easing: rona_core::EasingKind,
        custom_wgsl: Option<String>,
    },
    SetAudioFadePan {
        track_idx: usize,
        clip_id: Uuid,
        fade_in: f64,
        fade_out: f64,
        pan: f32,
    },
    UpdateDocumentSettings {
        title: String,
        width: u32,
        height: u32,
        fps: u32,
        bg_hex: Option<String>,
    },

    // ── Manajemen Multi-Track Dinamis & Adjustment Layer ──────────────────
    AddTrack {
        name: String,
        kind: rona_reel::TrackKind,
    },
    RemoveTrack(usize),
    MoveTrack { track_idx: usize, delta: isize },
    ToggleTrackVisible(usize),
    ToggleTrackLocked(usize),
    ToggleTrackSolo(usize),
    AddAdjustmentClip,

    // ── Pustaka Template `.rona` Pengguna ─────────────────────────────────
    SaveClipAsTemplate {
        track_idx: usize,
        clip_id: Uuid,
        name: String,
        category: rona_files::UserTemplateCategory,
    },
    SaveProjectAsTemplate(String),
    ApplyReelTemplate(rona_core::RonaPackage),
    DeleteUserTemplate(PathBuf),
    #[allow(dead_code)]
    RefreshUserTemplates,
    ApplyAdjustmentTemplate {
        track_idx: usize,
        clip_id: Uuid,
        pkg: rona_core::RonaPackage,
    },
    #[allow(dead_code)]
    AddAdjustmentPreset(rona_core::RonaPackage),

    // ── Kurva Kecepatan Dinamis (Speed Ramp) ──────────────────────────────
    ApplySpeedRampPreset {
        track_idx: usize,
        clip_id: Uuid,
        preset: rona_core::SpeedRampPreset,
    },

    // ── Equalizer Audio 3-Band & Gain dB ──────────────────────────────────
    SetClipAudioEq {
        track_idx: usize,
        clip_id: Uuid,
        eq: rona_core::AudioEq,
    },

    // ── Compound Clip / Pre-Comp ──────────────────────────────────────────
    CreateCompoundClip {
        clip_ids: Vec<Uuid>,
        name: String,
    },
    UngroupCompoundClip {
        track_idx: usize,
        clip_id: Uuid,
    },

    // ── Track Matte Lintas Track ──────────────────────────────────────────
    SetClipTrackMatte {
        track_idx: usize,
        clip_id: Uuid,
        matte_clip_id: Option<Uuid>,
        kind: rona_core::MaskKind,
        feather: f32,
    },

    // ── Custom WGSL Shader Effect ─────────────────────────────────────────
    AddShaderEffectClip(rona_reel::ShaderStarterPreset),
    UpdateShaderEffect {
        track_idx: usize,
        clip_id: Uuid,
        mix: f32,
        uniforms: std::collections::HashMap<String, rona_core::ShaderUniform>,
        source: Option<rona_core::ShaderSource>,
        inputs: Option<Vec<rona_core::InputDef>>,
    },

    // ── Proxy Preview Cache ───────────────────────────────────────────────
}

/// Spesifikasi pencatatan riwayat Undo untuk satu `ReelCommand`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoSpec {
    /// Label aksi singkat berbahasa Indonesia untuk ditampilkan pada tooltip Undo/Redo.
    pub label: &'static str,
    /// Jika `Some(key)`, aksi beruntun dengan kunci sama dalam jendela waktu coalescing
    /// akan digabung menjadi satu langkah Undo (ideal untuk slider, drag, dan mengetik).
    pub coalesce_key: Option<String>,
}

impl ReelCommand {
    /// Mengembalikan spesifikasi pencatatan Undo otomatis sebelum perintah dieksekusi.
    /// Mengembalikan `None` untuk perintah non-mutasi (pemutaran, seleksi, navigasi,
    /// ekspor, undo/redo, atau dialog berkas yang mencatat undo setelah berkas dipilih).
    pub fn undo_spec(&self) -> Option<UndoSpec> {
        let discrete = |label: &'static str| {
            Some(UndoSpec {
                label,
                coalesce_key: None,
            })
        };
        let coalesced = |label: &'static str, key: String| {
            Some(UndoSpec {
                label,
                coalesce_key: Some(key),
            })
        };

        match self {
            // Non-mutasi / lifecycle / ditangani langsung di handler
            Self::GoHome
            | Self::Undo
            | Self::Redo
            | Self::ExportVideo
            | Self::CancelExport
            | Self::SaveProjectRona
            | Self::SaveProjectRonaAs
            | Self::SaveProjectRonaUniversal
            | Self::OpenProjectRonaDialog
            | Self::RefreshProjects
            | Self::RenameProject(_)
            | Self::OpenProjectRona(_)
            | Self::NewProject
            | Self::ImportMedia
            | Self::PasteMedia
            | Self::RefreshElements
            | Self::ImportElementRnef
            | Self::RemoveMediaAsset(_)
            | Self::TogglePlay
            | Self::SkipStart
            | Self::SkipEnd
            | Self::ToggleLoop
            | Self::SeekTo(_)
            | Self::SelectClip { .. }
            | Self::DeselectClip
            | Self::OpenTransitionBoundary { .. }
            | Self::ImportSrtFile { .. }
            | Self::SetProjectScript(_) | Self::RunScriptInit | Self::SetProjectInput(_, _) | Self::ExportSrtFile
            | Self::SaveClipAsTemplate { .. }
            | Self::SaveProjectAsTemplate(_)
            | Self::DeleteUserTemplate(_)
            | Self::RefreshUserTemplates => None,

            // Aksi diskrit (1 klik = 1 langkah Undo)
            Self::ApplyReelTemplate(_) => discrete("Terapkan Template"),
            Self::AddElement(_) => discrete("Tambah Elemen"),
            Self::AddClipAsset(_) => discrete("Tambah Klip Media"),
            Self::SplitClip => discrete("Potong Klip"),
            Self::DuplicateClip => discrete("Duplikat Klip"),
            Self::RemoveClip => discrete("Hapus Klip"),
            Self::ReorderVideoClip { .. } => discrete("Urutkan Klip Video"),
            Self::ToggleKeyframe => discrete("Ubah Keyframe"),
            Self::TogglePropKeyframe { .. } => discrete("Ubah Keyframe Properti"),
            Self::ToggleMaskPropKeyframe { .. } => discrete("Ubah Keyframe Mask"),
            Self::SetKeyframeEasing { .. } => discrete("Ubah Kurva Keyframe"),
            Self::ToggleClipFlags { .. } => discrete("Ubah Status Klip"),
            Self::SetClipDropShadow { .. } => discrete("Ubah Bayangan Klip"),
            Self::AddClipMask { .. } => discrete("Tambah Mask"),
            Self::RemoveClipMask { .. } => discrete("Hapus Mask"),
            Self::SetClipMotion { .. } => discrete("Ubah Animasi Klip"),
            Self::AddTextPreset(_) => discrete("Tambah Template Teks"),
            Self::ApplyTextTemplate { .. } => discrete("Terapkan Template Teks"),
            Self::GenerateSubtitles { .. } => discrete("Buat Subtitle"),
            Self::RestyleAllSubtitles(_) => discrete("Terapkan Gaya Semua Subtitle"),
            Self::AddTransitionClip { .. } => discrete("Tambah Transisi"),
            Self::AddTrack { .. } => discrete("Tambah Track"),
            Self::RemoveTrack(_) => discrete("Hapus Track"),
            Self::MoveTrack { .. } => discrete("Ubah Urutan Track"),
            Self::ToggleTrackVisible(_) => discrete("Ubah Visibilitas Track"),
            Self::ToggleTrackLocked(_) => discrete("Kunci/Buka Track"),
            Self::ToggleTrackSolo(_) => discrete("Ubah Solo Track"),
            Self::AddAdjustmentClip => discrete("Tambah Adjustment Layer"),
            Self::ApplyAdjustmentTemplate { .. } => discrete("Terapkan Preset Adjustment"),
            Self::AddAdjustmentPreset(_) => discrete("Tambah Preset Adjustment"),
            Self::ApplySpeedRampPreset { .. } => discrete("Terapkan Preset Speed Ramp"),
            Self::CreateCompoundClip { .. } => discrete("Buat Compound Clip"),
            Self::UngroupCompoundClip { .. } => discrete("Pisah Compound Clip"),
            Self::AddShaderEffectClip(_) => discrete("Tambah Efek Shader WGSL"),

            // Aksi kontinu (slider / drag / ketik — digabung per klip & jenis properti)
            Self::SetClipAudioEq { clip_id, .. } => coalesced("Ubah Audio EQ", format!("audio_eq:{clip_id}")),
            Self::MoveClip { clip_id, .. } => coalesced("Geser Klip", format!("move:{clip_id}")),
            Self::TrimClip { clip_id, .. } => coalesced("Pangkas Klip", format!("trim:{clip_id}")),
            Self::TransformClip { clip_id, .. } => {
                coalesced("Ubah Transformasi", format!("transform:{clip_id}"))
            }
            Self::UpdateClipProps { clip_id, .. } => {
                coalesced("Ubah Properti Klip", format!("props:{clip_id}"))
            }
            Self::SetClipInput { clip_id, key, .. } => {
                coalesced("Ubah Parameter", format!("input:{clip_id}:{key}"))
            }
            Self::MoveKeyframe {
                clip_id, kf_idx, ..
            } => coalesced("Geser Keyframe", format!("move_kf:{clip_id}:{kf_idx}")),
            Self::SetClipRotation { clip_id, .. } => {
                coalesced("Ubah Rotasi", format!("rot:{clip_id}"))
            }
            Self::SetClipPlacement { clip_id, .. } => {
                coalesced("Ubah Posisi Klip", format!("placement:{clip_id}"))
            }
            Self::SetClipStyleProps { clip_id, .. } => {
                coalesced("Ubah Gaya & Crop", format!("style:{clip_id}"))
            }
            Self::SetClipColorAdjust { clip_id, .. } => {
                coalesced("Sesuaikan Warna", format!("color:{clip_id}"))
            }
            Self::SetClipChromaKey { clip_id, .. } => {
                coalesced("Ubah Chroma Key", format!("chroma:{clip_id}"))
            }
            Self::SetClipFxFilters { clip_id, .. } => {
                coalesced("Ubah Efek GPU", format!("fx:{clip_id}"))
            }
            Self::SetClipShadowsStroke { clip_id, .. } => {
                coalesced("Ubah Border & Bayangan", format!("stroke_shadow:{clip_id}"))
            }
            Self::SetClipBlur { clip_id, .. } => coalesced("Ubah Blur", format!("blur:{clip_id}")),
            Self::UpdateShaderEffect { clip_id, .. } => {
                coalesced("Ubah Efek Shader", format!("shader:{clip_id}"))
            }
            Self::SetClipTrackMatte { clip_id, .. } => {
                coalesced("Ubah Track Matte", format!("track_matte:{clip_id}"))
            }
            Self::SetClipMask(mp) => {
                coalesced("Ubah Mask", format!("mask:{}:{:?}", mp.clip_id, mp.mask_id))
            }
            Self::SetCanvasBackground(_) => {
                coalesced("Ubah Latar Kanvas", "canvas_bg".to_string())
            }
            Self::SetClipMeta { clip_id, .. } => {
                coalesced("Ubah Info Klip", format!("meta:{clip_id}"))
            }
            Self::UpdateTextClip { clip_id, .. } => {
                coalesced("Ubah Teks & Gaya", format!("text:{clip_id}"))
            }
            Self::UpdateTransitionClip { clip_id, .. } => {
                coalesced("Ubah Transisi", format!("transition:{clip_id}"))
            }
            Self::SetAudioFadePan { clip_id, .. } => {
                coalesced("Ubah Fade & Pan Audio", format!("audio_fp:{clip_id}"))
            }
            Self::UpdateDocumentSettings { .. } => {
                coalesced("Ubah Pengaturan Proyek", "doc_settings".to_string())
            }
        }
    }
}

impl ReelActions {
    /// Mendorong `ReelCommand` terstruktur langsung ke antrean eksekusi frame ini.
    pub fn push(&mut self, cmd: ReelCommand) {
        self.commands.push(cmd);
    }

    /// Mengonversi seluruh field `ReelActions` (termasuk antrean `commands`) menjadi satu
    /// daftar `Vec<ReelCommand>` berurutan untuk dieksekusi terpusat oleh `RonaApp`.
    pub fn into_commands(self) -> Vec<ReelCommand> {
        let mut cmds = Vec::with_capacity(self.commands.len() + 4);

        if self.go_home {
            cmds.push(ReelCommand::GoHome);
        }
        if self.undo {
            cmds.push(ReelCommand::Undo);
        }
        if self.redo {
            cmds.push(ReelCommand::Redo);
        }
        cmds.extend(self.commands);

        if self.import_media {
            cmds.push(ReelCommand::ImportMedia);
        }
        if self.paste_media {
            cmds.push(ReelCommand::PasteMedia);
        }
        if self.refresh_elements {
            cmds.push(ReelCommand::RefreshElements);
        }
        if self.import_element_rnef {
            cmds.push(ReelCommand::ImportElementRnef);
        }
        if let Some(el_id) = self.add_element_id {
            cmds.push(ReelCommand::AddElement(el_id));
        }
        if let Some(asset_id) = self.remove_media_asset_id {
            cmds.push(ReelCommand::RemoveMediaAsset(asset_id));
        }
        if let Some(asset_id) = self.add_clip_asset_id {
            cmds.push(ReelCommand::AddClipAsset(asset_id));
        }
        if self.split_clip {
            cmds.push(ReelCommand::SplitClip);
        }
        if self.duplicate_clip {
            cmds.push(ReelCommand::DuplicateClip);
        }
        if self.remove_clip {
            cmds.push(ReelCommand::RemoveClip);
        }
        if let Some((track_idx, clip_id, new_start)) = self.move_clip {
            cmds.push(ReelCommand::MoveClip {
                track_idx,
                clip_id,
                new_start,
            });
        }
        if let Some((clip_id, target_idx)) = self.reorder_video_clip {
            cmds.push(ReelCommand::ReorderVideoClip {
                clip_id,
                target_idx,
            });
        }
        if let Some((track_idx, clip_id, new_start, new_dur, new_in)) = self.trim_clip {
            cmds.push(ReelCommand::TrimClip {
                track_idx,
                clip_id,
                new_start,
                new_dur,
                new_in,
            });
        }
        if self.toggle_play {
            cmds.push(ReelCommand::TogglePlay);
        }
        if self.skip_start {
            cmds.push(ReelCommand::SkipStart);
        }
        if self.skip_end {
            cmds.push(ReelCommand::SkipEnd);
        }
        if self.toggle_loop {
            cmds.push(ReelCommand::ToggleLoop);
        }
        if let Some(t) = self.seek_to {
            cmds.push(ReelCommand::SeekTo(t));
        }
        if let Some((track_idx, clip_idx, clip_id)) = self.select_clip {
            cmds.push(ReelCommand::SelectClip {
                track_idx,
                clip_idx,
                clip_id,
            });
        }
        if self.deselect_clip {
            cmds.push(ReelCommand::DeselectClip);
        }
        if let Some((track_idx, clip_id, scale, pos_x, pos_y)) = self.transform_clip {
            cmds.push(ReelCommand::TransformClip {
                track_idx,
                clip_id,
                scale,
                pos_x,
                pos_y,
            });
        }
        if let Some((track_idx, clip_id, scale, pos_x, pos_y, opacity, volume, speed)) =
            self.update_clip_props
        {
            cmds.push(ReelCommand::UpdateClipProps {
                track_idx,
                clip_id,
                scale,
                pos_x,
                pos_y,
                opacity,
                volume,
                speed,
            });
        }
        if let Some((track_idx, clip_id, key, val)) = self.set_clip_input {
            cmds.push(ReelCommand::SetClipInput {
                track_idx,
                clip_id,
                key,
                val,
            });
        }
        if let Some((track_idx, clip_id, kf_idx, new_local_time)) = self.move_keyframe {
            cmds.push(ReelCommand::MoveKeyframe {
                track_idx,
                clip_id,
                kf_idx,
                new_local_time,
            });
        }
        if let Some((track_idx, clip_id, muted, reversed)) = self.toggle_clip_flags {
            cmds.push(ReelCommand::ToggleClipFlags {
                track_idx,
                clip_id,
                muted,
                reversed,
            });
        }
        if let Some((track_idx, clip_id, rot_deg)) = self.set_clip_rotation {
            cmds.push(ReelCommand::SetClipRotation {
                track_idx,
                clip_id,
                rot_deg,
            });
        }
        if let Some((track_idx, clip_id, kf_time, easing)) = self.set_keyframe_easing {
            cmds.push(ReelCommand::SetKeyframeEasing {
                track_idx,
                clip_id,
                kf_time,
                easing,
            });
        }
        if let Some((track_idx, clip_id, prop, value)) = self.toggle_prop_keyframe {
            cmds.push(ReelCommand::TogglePropKeyframe {
                track_idx,
                clip_id,
                prop,
                value,
            });
        }
        if let Some((track_idx, clip_id, placement)) = self.set_clip_placement {
            cmds.push(ReelCommand::SetClipPlacement {
                track_idx,
                clip_id,
                placement,
            });
        }
        if let Some((track_idx, clip_id, opacity, blend_mode, corner_radius, crop)) =
            self.set_clip_style_props
        {
            cmds.push(ReelCommand::SetClipStyleProps {
                track_idx,
                clip_id,
                opacity,
                blend_mode,
                corner_radius,
                crop,
            });
        }
        if let Some((track_idx, clip_id, blur_radius)) = self.set_clip_blur {
            cmds.push(ReelCommand::SetClipBlur {
                track_idx,
                clip_id,
                blur_radius,
            });
        }
        if let Some((track_idx, clip_id, shape)) = self.add_clip_mask {
            cmds.push(ReelCommand::AddClipMask {
                track_idx,
                clip_id,
                shape,
            });
        }
        if let Some((track_idx, clip_id, mask_id)) = self.remove_clip_mask {
            cmds.push(ReelCommand::RemoveClipMask {
                track_idx,
                clip_id,
                mask_id,
            });
        }
        if let Some(mp) = self.set_clip_mask {
            cmds.push(ReelCommand::SetClipMask(mp));
        }
        if let Some((track_idx, clip_id, mask_node_id, prop, value)) =
            self.toggle_mask_prop_keyframe
        {
            cmds.push(ReelCommand::ToggleMaskPropKeyframe {
                track_idx,
                clip_id,
                mask_node_id,
                prop,
                value,
            });
        }
        if let Some((track_idx, clip_id, adjust)) = self.set_clip_color_adjust {
            cmds.push(ReelCommand::SetClipColorAdjust {
                track_idx,
                clip_id,
                adjust,
            });
        }
        if let Some((track_idx, clip_id, filters)) = self.set_clip_fx_filters {
            cmds.push(ReelCommand::SetClipFxFilters {
                track_idx,
                clip_id,
                filters,
            });
        }
        if let Some((track_idx, clip_id, chroma_key)) = self.set_clip_chroma_key {
            cmds.push(ReelCommand::SetClipChromaKey {
                track_idx,
                clip_id,
                chroma_key,
            });
        }
        if let Some((track_idx, clip_id, enabled)) = self.set_clip_drop_shadow {
            cmds.push(ReelCommand::SetClipDropShadow {
                track_idx,
                clip_id,
                enabled,
            });
        }
        if let Some((track_idx, clip_id, drop_shadow, inner_shadow, stroke)) =
            self.set_clip_shadows_stroke
        {
            cmds.push(ReelCommand::SetClipShadowsStroke {
                track_idx,
                clip_id,
                drop_shadow,
                inner_shadow,
                stroke,
            });
        }
        if let Some(bg) = self.set_canvas_background {
            cmds.push(ReelCommand::SetCanvasBackground(bg));
        }
        if let Some((track_idx, clip_id, name, visible, locked, solo, media_fit, loop_media)) =
            self.set_clip_meta
        {
            cmds.push(ReelCommand::SetClipMeta {
                track_idx,
                clip_id,
                name,
                visible,
                locked,
                solo,
                media_fit,
                loop_media,
            });
        }
        if let Some((track_idx, clip_id, in_preset, out_preset, loop_preset)) = self.set_clip_motion
        {
            cmds.push(ReelCommand::SetClipMotion {
                track_idx,
                clip_id,
                in_preset,
                out_preset,
                loop_preset,
            });
        }
        if let Some((left_clip_id, right_clip_id, boundary_time, existing_transition_id)) =
            self.open_transition_boundary
        {
            cmds.push(ReelCommand::OpenTransitionBoundary {
                left_clip_id,
                right_clip_id,
                boundary_time,
                existing_transition_id,
            });
        }
        if let Some((input, start_sec, dur_sec, max_words, style, replace_existing)) =
            self.generate_subtitles
        {
            cmds.push(ReelCommand::GenerateSubtitles {
                input,
                start_sec,
                dur_sec,
                max_words,
                style,
                replace_existing,
            });
        }
        if let Some((max_words, style, replace_existing)) = self.import_srt_file {
            cmds.push(ReelCommand::ImportSrtFile {
                max_words,
                style,
                replace_existing,
            });
        }
        if self.export_srt_file {
            cmds.push(ReelCommand::ExportSrtFile);
        }
        if let Some(script_opt) = self.set_project_script {
            cmds.push(ReelCommand::SetProjectScript(script_opt));
        }
        if self.run_script_init {
            cmds.push(ReelCommand::RunScriptInit);
        }
        if let Some((k, v)) = self.set_project_input {
            cmds.push(ReelCommand::SetProjectInput(k, v));
        }
        if let Some(cap_style) = self.restyle_all_subtitles {
            cmds.push(ReelCommand::RestyleAllSubtitles(cap_style));
        }
        if let Some((track_idx, clip_id, kind, duration, direction_deg, easing, custom_wgsl)) =
            self.update_transition_clip
        {
            cmds.push(ReelCommand::UpdateTransitionClip {
                track_idx,
                clip_id,
                kind,
                duration,
                direction_deg,
                easing,
                custom_wgsl,
            });
        }
        if let Some((name, kind, duration, direction_deg, easing)) = self.add_transition_clip {
            cmds.push(ReelCommand::AddTransitionClip {
                name,
                kind,
                duration,
                direction_deg,
                easing,
            });
        }
        if let Some((track_idx, clip_id, fade_in, fade_out, pan)) = self.set_audio_fade_pan {
            cmds.push(ReelCommand::SetAudioFadePan {
                track_idx,
                clip_id,
                fade_in,
                fade_out,
                pan,
            });
        }
        if let Some((title, width, height, fps, bg_hex)) = self.update_document_settings {
            cmds.push(ReelCommand::UpdateDocumentSettings {
                title,
                width,
                height,
                fps,
                bg_hex,
            });
        }
        if self.save_project_rona {
            cmds.push(ReelCommand::SaveProjectRona);
        }
        if self.save_project_rona_as {
            cmds.push(ReelCommand::SaveProjectRonaAs);
        }
        if self.save_project_rona_universal {
            cmds.push(ReelCommand::SaveProjectRonaUniversal);
        }
        if self.open_project_rona_dialog {
            cmds.push(ReelCommand::OpenProjectRonaDialog);
        }
        if let Some(name) = self.rename_project {
            cmds.push(ReelCommand::RenameProject(name));
        }
        if self.refresh_projects {
            cmds.push(ReelCommand::RefreshProjects);
        }
        if let Some(path) = self.open_project_rona {
            cmds.push(ReelCommand::OpenProjectRona(path));
        }
        if self.new_project {
            cmds.push(ReelCommand::NewProject);
        }
        if let Some(pkg) = self.add_text_preset {
            cmds.push(ReelCommand::AddTextPreset(pkg));
        }
        if let Some((track_idx, clip_id, pkg)) = self.apply_text_template {
            cmds.push(ReelCommand::ApplyTextTemplate {
                track_idx,
                clip_id,
                pkg,
            });
        }
        if let Some((track_idx, clip_id, text, body)) = self.update_text_clip {
            cmds.push(ReelCommand::UpdateTextClip {
                track_idx,
                clip_id,
                text,
                body,
            });
        }
        if self.toggle_keyframe {
            cmds.push(ReelCommand::ToggleKeyframe);
        }
        if self.export_video {
            cmds.push(ReelCommand::ExportVideo);
        }
        if self.cancel_export {
            cmds.push(ReelCommand::CancelExport);
        }

        cmds
    }
}
