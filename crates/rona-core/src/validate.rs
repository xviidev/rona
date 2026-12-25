//! Validasi struktural & invarian dokumen `Scene` (Schema v1).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::content::Content;
use crate::primitives::Length;
use crate::scene::{Node, Scene};

/// Batas kedalaman maksimum pohon `Node` / `Composition` bersarang untuk mencegah stack overflow.
pub const MAX_SCENE_DEPTH: usize = 128;

/// Tingkat keparahan temuan validasi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationSeverity {
    Warning,
    Error,
}

/// Kode kategori temuan validasi untuk inspeksi terprogram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationCode {
    DuplicateNodeId,
    NonFiniteFloat,
    NegativeDuration,
    InvalidSceneSpec,
    InvalidDimensions,
    InvalidPlaybackSpeed,
    SelfMaskReference,
    MaskCycle,
    MaxDepthExceeded,
    DanglingMaskReference,
    DanglingTransitionTarget,
    EmptyEffectId,
    EmptyTransitionId,
    DuplicateInputKey,
}

/// Satu temuan hasil pemeriksaan `Scene::validate()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub node_id: Uuid,
    pub node_name: String,
    pub severity: ValidationSeverity,
    pub code: ValidationCode,
    pub message: String,
}

impl Scene {
    /// Memvalidasi seluruh `Scene` dan pohon `Node`-nya.
    pub fn validate(&self) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();
        if self.width == 0 || self.height == 0 || self.fps == 0 {
            push_issue(
                &mut issues,
                &self.root,
                ValidationSeverity::Error,
                ValidationCode::InvalidSceneSpec,
                format!(
                    "Scene harus memiliki width > 0, height > 0, dan fps > 0 (ditemukan {}x{} @ {}fps)",
                    self.width, self.height, self.fps
                ),
            );
        }

        let mut seen_inputs = HashSet::new();
        for inp in &self.inputs {
            if !seen_inputs.insert(inp.key.as_str()) {
                push_issue(
                    &mut issues,
                    &self.root,
                    ValidationSeverity::Error,
                    ValidationCode::DuplicateInputKey,
                    format!("Duplikasi key input pada Scene: `{}`", inp.key),
                );
            }
        }

        let mut all_ids = HashSet::new();
        let mut mask_edges: HashMap<Uuid, (String, Vec<Uuid>)> = HashMap::new();
        collect_ids_and_duplicates(&self.root, 0, &mut all_ids, &mut mask_edges, &mut issues);
        detect_mask_cycles(&mask_edges, &mut issues);
        validate_node_recursive(&self.root, 0, &all_ids, &mut issues);
        issues
    }

    /// Mengembalikan `true` jika tidak ada `ValidationSeverity::Error`.
    pub fn is_valid(&self) -> bool {
        !self
            .validate()
            .iter()
            .any(|i| i.severity == ValidationSeverity::Error)
    }
}

fn push_issue(
    issues: &mut Vec<ValidationIssue>,
    node: &Node,
    severity: ValidationSeverity,
    code: ValidationCode,
    message: impl Into<String>,
) {
    issues.push(ValidationIssue {
        node_id: node.id,
        node_name: node.name.clone(),
        severity,
        code,
        message: message.into(),
    });
}

fn collect_ids_and_duplicates(
    node: &Node,
    depth: usize,
    seen: &mut HashSet<Uuid>,
    mask_edges: &mut HashMap<Uuid, (String, Vec<Uuid>)>,
    issues: &mut Vec<ValidationIssue>,
) {
    if depth > MAX_SCENE_DEPTH {
        push_issue(
            issues,
            node,
            ValidationSeverity::Error,
            ValidationCode::MaxDepthExceeded,
            format!("Kedalaman pohon node melebihi batas maksimum ({MAX_SCENE_DEPTH})"),
        );
        return;
    }
    if !seen.insert(node.id) {
        push_issue(
            issues,
            node,
            ValidationSeverity::Error,
            ValidationCode::DuplicateNodeId,
            format!("Duplikasi UUID node ditemukan di dalam pohon: {}", node.id),
        );
    }
    let targets: Vec<Uuid> = node
        .style
        .masks
        .iter()
        .filter_map(|m| m.mask_node_id)
        .filter(|mid| *mid != node.id)
        .collect();
    if !targets.is_empty() {
        mask_edges.insert(node.id, (node.name.clone(), targets));
    }
    for child in &node.children {
        collect_ids_and_duplicates(child, depth + 1, seen, mask_edges, issues);
    }
}

fn detect_mask_cycles(
    mask_edges: &HashMap<Uuid, (String, Vec<Uuid>)>,
    issues: &mut Vec<ValidationIssue>,
) {
    // 0 = belum dikunjungi, 1 = di jalur aktif, 2 = selesai
    let mut state: HashMap<Uuid, u8> = HashMap::new();
    fn dfs(
        cur: Uuid,
        edges: &HashMap<Uuid, (String, Vec<Uuid>)>,
        state: &mut HashMap<Uuid, u8>,
        issues: &mut Vec<ValidationIssue>,
    ) {
        state.insert(cur, 1);
        if let Some((name, nexts)) = edges.get(&cur) {
            for &nxt in nexts {
                match state.get(&nxt).copied().unwrap_or(0) {
                    1 => {
                        issues.push(ValidationIssue {
                            node_id: cur,
                            node_name: name.clone(),
                            severity: ValidationSeverity::Error,
                            code: ValidationCode::MaskCycle,
                            message: format!(
                                "Siklus referensi mask terdeteksi antara node `{cur}` dan `{nxt}`"
                            ),
                        });
                    }
                    0 => dfs(nxt, edges, state, issues),
                    _ => {}
                }
            }
        }
        state.insert(cur, 2);
    }

    let mut keys: Vec<Uuid> = mask_edges.keys().copied().collect();
    keys.sort();
    for id in keys {
        if state.get(&id).copied().unwrap_or(0) == 0 {
            dfs(id, mask_edges, &mut state, issues);
        }
    }
}

fn check_finite_f32(issues: &mut Vec<ValidationIssue>, node: &Node, field: &str, val: f32) {
    if !val.is_finite() {
        push_issue(
            issues,
            node,
            ValidationSeverity::Error,
            ValidationCode::NonFiniteFloat,
            format!("Field `{field}` bernilai non-finit ({val})"),
        );
    }
}

fn check_finite_f64(issues: &mut Vec<ValidationIssue>, node: &Node, field: &str, val: f64) {
    if !val.is_finite() {
        push_issue(
            issues,
            node,
            ValidationSeverity::Error,
            ValidationCode::NonFiniteFloat,
            format!("Field `{field}` bernilai non-finit ({val})"),
        );
    }
}

fn validate_node_recursive(
    node: &Node,
    depth: usize,
    all_ids: &HashSet<Uuid>,
    issues: &mut Vec<ValidationIssue>,
) {
    if depth > MAX_SCENE_DEPTH {
        return;
    }
    // 1. Timing
    check_finite_f64(issues, node, "timing.start", node.timing.start);
    if let Some(d) = node.timing.duration {
        check_finite_f64(issues, node, "timing.duration", d);
        if d < 0.0 {
            push_issue(
                issues,
                node,
                ValidationSeverity::Error,
                ValidationCode::NegativeDuration,
                format!("timing.duration tidak boleh negatif ({d})"),
            );
        }
    }

    // 2. Frame & Transform
    for (name, val) in [
        ("transform.scale.x", node.transform.scale.x),
        ("transform.scale.y", node.transform.scale.y),
        ("transform.rotation", node.transform.rotation),
        ("transform.skew.x", node.transform.skew.x),
        ("transform.skew.y", node.transform.skew.y),
        ("transform.anchor.x", node.transform.anchor.x),
        ("transform.anchor.y", node.transform.anchor.y),
        ("frame.flex.grow", node.frame.flex.grow),
        ("frame.flex.shrink", node.frame.flex.shrink),
    ] {
        check_finite_f32(issues, node, name, val);
    }

    for (name, len) in [("frame.x", node.frame.x), ("frame.y", node.frame.y)] {
        if let Length::Px(v) | Length::Percent(v) = len {
            check_finite_f32(issues, node, name, v);
        }
    }

    for (name, len) in [
        ("frame.width.value", node.frame.width.value),
        ("frame.width.min", node.frame.width.min),
        ("frame.width.max", node.frame.width.max),
        ("frame.height.value", node.frame.height.value),
        ("frame.height.min", node.frame.height.min),
        ("frame.height.max", node.frame.height.max),
    ] {
        if let Length::Px(v) | Length::Percent(v) = len {
            check_finite_f32(issues, node, name, v);
            if v < 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidDimensions,
                    format!("{name} tidak boleh negatif ({v})"),
                );
            }
        }
    }

    // 3. Style & Masks
    check_finite_f32(issues, node, "style.opacity", node.style.opacity);
    for mask in &node.style.masks {
        check_finite_f32(issues, node, "style.masks.feather", mask.feather);
        if let Some(mid) = mask.mask_node_id {
            if mid == node.id {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::SelfMaskReference,
                    "Node tidak boleh menggunakan dirinya sendiri sebagai mask",
                );
            } else if !all_ids.contains(&mid) {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Warning,
                    ValidationCode::DanglingMaskReference,
                    format!("mask_node_id ({mid}) tidak ditemukan di dalam Scene"),
                );
            }
        }
    }

    // 4. Audio
    check_finite_f32(issues, node, "audio.volume", node.audio.volume);
    check_finite_f32(issues, node, "audio.pan", node.audio.pan);
    check_finite_f64(issues, node, "audio.fade.in_sec", node.audio.fade.in_sec);
    check_finite_f64(issues, node, "audio.fade.out_sec", node.audio.fade.out_sec);

    // 5. Animation tracks
    for (path, track) in &node.anim.tracks {
        for kf in &track.keyframes {
            check_finite_f64(issues, node, &format!("anim.{path}.time"), kf.time);
            if !kf.value.is_finite() {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::NonFiniteFloat,
                    format!("Keyframe pada track `{path}` memiliki nilai non-finit"),
                );
            }
        }
    }

    // 6. Content
    match &node.content {
        Content::Video { speed, .. } | Content::Audio { speed, .. } => {
            check_finite_f64(issues, node, "content.speed", *speed);
            if *speed <= 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidPlaybackSpeed,
                    format!("Kecepatan playback harus > 0 (ditemukan {speed})"),
                );
            }
        }
        Content::Effect(spec) => {
            if spec.id.trim().is_empty() {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::EmptyEffectId,
                    "EffectSpec.id tidak boleh kosong (contoh: \"base:blur\" atau \"vendor:crt\")",
                );
            }
            for (k, v) in &spec.params {
                if !v.fallback().is_finite() {
                    push_issue(
                        issues,
                        node,
                        ValidationSeverity::Error,
                        ValidationCode::NonFiniteFloat,
                        format!("Parameter efek `{k}` bernilai non-finit"),
                    );
                }
            }
        }
        Content::Transition(spec) => {
            if spec.id.trim().is_empty() {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::EmptyTransitionId,
                    "TransitionSpec.id tidak boleh kosong (contoh: \"base:crossfade\")",
                );
            }
            for target in [spec.target_a, spec.target_b].into_iter().flatten() {
                if !all_ids.contains(&target) {
                    push_issue(
                        issues,
                        node,
                        ValidationSeverity::Warning,
                        ValidationCode::DanglingTransitionTarget,
                        format!("Target transisi ({target}) tidak ditemukan di dalam Scene"),
                    );
                }
            }
        }
        Content::Composition {
            scene: Some(sub),
            speed,
            ..
        } => {
            check_finite_f64(issues, node, "content.speed", *speed);
            if *speed <= 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidPlaybackSpeed,
                    format!("Kecepatan playback composition harus > 0 (ditemukan {speed})"),
                );
            }
            if depth + 1 > MAX_SCENE_DEPTH {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::MaxDepthExceeded,
                    format!("Composition bersarang melebihi batas kedalaman ({MAX_SCENE_DEPTH})"),
                );
            } else {
                let mut sub_ids = HashSet::new();
                let mut sub_masks = HashMap::new();
                collect_ids_and_duplicates(
                    &sub.root,
                    depth + 1,
                    &mut sub_ids,
                    &mut sub_masks,
                    issues,
                );
                detect_mask_cycles(&sub_masks, issues);
                validate_node_recursive(&sub.root, depth + 1, &sub_ids, issues);
            }
        }
        _ => {}
    }

    for child in &node.children {
        validate_node_recursive(child, depth + 1, all_ids, issues);
    }
}
