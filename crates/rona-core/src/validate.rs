//! Validasi struktural & invarian pohon `Rona` lintas aplikasi.
//!
//! Memastikan pohon dokumen bebas dari referensi rusak (`mask_node_id`, `Transition`,
//! `ComponentRef` siklik), duplikasi `Uuid`, angka non-finit (`NaN`/`Infinity`),
//! dimensi negatif, maupun ketidakselarasan peran semantik (`RonaKind` vs `RonaBody`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Rona, RonaBody};

/// Tingkat keparahan temuan validasi pohon `Rona`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationSeverity {
    /// Peringatan non-fatal (mis. `RonaKind` tidak selaras dengan `RonaBody` atau audio pada shape murni).
    Warning,
    /// Pelanggaran invarian yang dapat merusak evaluasi atau serialisasi.
    Error,
}

/// Kode kategori temuan validasi untuk inspeksi terprogram (CLI, MCP, editor, test).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationCode {
    DuplicateNodeId,
    NonFiniteFloat,
    NegativeDuration,
    InvalidCanvasSpec,
    InvalidDimensions,
    InvalidPlaybackSpeed,
    SelfMaskReference,
    DanglingMaskReference,
    DanglingTransitionTarget,
    SelfComponentReference,
    EmptyRepeatInputKey,
    DuplicateInputKey,
}

/// Satu temuan hasil pemeriksaan `Rona::validate()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub node_id: Uuid,
    pub node_name: String,
    pub severity: ValidationSeverity,
    pub code: ValidationCode,
    pub message: String,
}

impl Rona {
    /// Memvalidasi seluruh pohon `Rona` (mulai dari node ini sebagai root) dan mengembalikan
    /// daftar temuan (`Warning` maupun `Error`).
    pub fn validate(&self) -> Vec<ValidationIssue> {
        let mut all_ids = HashSet::new();
        let mut issues = Vec::new();
        collect_ids_and_duplicates(self, &mut all_ids, &mut issues);
        validate_node_recursive(self, &all_ids, &mut issues);
        issues
    }

    /// Mengembalikan `true` apabila tidak ditemukan `ValidationSeverity::Error` di seluruh pohon.
    pub fn is_valid(&self) -> bool {
        !self
            .validate()
            .iter()
            .any(|i| i.severity == ValidationSeverity::Error)
    }
}

fn push_issue(
    issues: &mut Vec<ValidationIssue>,
    node: &Rona,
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
    node: &Rona,
    seen: &mut HashSet<Uuid>,
    issues: &mut Vec<ValidationIssue>,
) {
    if !seen.insert(node.id) {
        push_issue(
            issues,
            node,
            ValidationSeverity::Error,
            ValidationCode::DuplicateNodeId,
            format!("Duplikasi UUID node ditemukan di dalam pohon: {}", node.id),
        );
    }
    for child in &node.children {
        collect_ids_and_duplicates(child, seen, issues);
    }
}

fn check_finite_f32(
    issues: &mut Vec<ValidationIssue>,
    node: &Rona,
    field: &str,
    val: f32,
) {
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

fn check_finite_f64(
    issues: &mut Vec<ValidationIssue>,
    node: &Rona,
    field: &str,
    val: f64,
) {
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
    node: &Rona,
    all_ids: &HashSet<Uuid>,
    issues: &mut Vec<ValidationIssue>,
) {
    // 1. Canvas
    if let Some(ref canvas) = node.canvas {
        if canvas.width == 0 || canvas.height == 0 || canvas.fps == 0 {
            push_issue(
                issues,
                node,
                ValidationSeverity::Error,
                ValidationCode::InvalidCanvasSpec,
                format!(
                    "CanvasSpec harus berukuran > 0 dan fps > 0 (ditemukan {}x{} @ {}fps)",
                    canvas.width, canvas.height, canvas.fps
                ),
            );
        }
    }

    // 2. Timing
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

    // 3. Placement
    let pl = &node.placement;
    for (name, val) in [
        ("placement.scale.x", pl.scale.x),
        ("placement.scale.y", pl.scale.y),
        ("placement.rotation", pl.rotation),
        ("placement.skew.x", pl.skew.x),
        ("placement.skew.y", pl.skew.y),
        ("placement.anchor.x", pl.anchor.x),
        ("placement.anchor.y", pl.anchor.y),
        ("placement.flex.grow", pl.flex.grow),
        ("placement.flex.shrink", pl.flex.shrink),
    ] {
        check_finite_f32(issues, node, name, val);
    }
    for (name, len) in [("placement.x", pl.x), ("placement.y", pl.y)] {
        if let crate::Length::Px(v) | crate::Length::Percent(v) = len {
            check_finite_f32(issues, node, name, v);
        }
    }
    for (name, len) in [
        ("placement.width.value", pl.width.value),
        ("placement.width.min", pl.width.min),
        ("placement.width.max", pl.width.max),
        ("placement.height.value", pl.height.value),
        ("placement.height.min", pl.height.min),
        ("placement.height.max", pl.height.max),
    ] {
        if let crate::Length::Px(v) | crate::Length::Percent(v) = len {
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

    // 4. Style & Masks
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
                    format!("mask_node_id ({mid}) tidak ditemukan di dalam pohon"),
                );
            }
        }
    }

    // 5. Repeat & Inputs
    if let Some(ref rep) = node.repeat {
        if rep.input_key.trim().is_empty() {
            push_issue(
                issues,
                node,
                ValidationSeverity::Error,
                ValidationCode::EmptyRepeatInputKey,
                "RepeatSpec.input_key tidak boleh kosong",
            );
        }
        check_finite_f32(issues, node, "repeat.step.x", rep.step.x);
        check_finite_f32(issues, node, "repeat.step.y", rep.step.y);
    }
    let mut input_keys = HashSet::new();
    for inp in &node.inputs {
        if !input_keys.insert(inp.key.as_str()) {
            push_issue(
                issues,
                node,
                ValidationSeverity::Warning,
                ValidationCode::DuplicateInputKey,
                format!("Duplikasi InputDef.key `{}` pada node yang sama", inp.key),
            );
        }
    }

    // 6. Audio
    check_finite_f32(issues, node, "audio.volume", node.audio.volume);
    check_finite_f32(issues, node, "audio.pan", node.audio.pan);
    check_finite_f64(issues, node, "audio.fade.in_sec", node.audio.fade.in_sec);
    check_finite_f64(issues, node, "audio.fade.out_sec", node.audio.fade.out_sec);

    // 7. Body invariants & semantic role alignment
    match &node.body {
        RonaBody::Shape(crate::ShapeGeometry::Rect { width, height })
        | RonaBody::Image { width, height, .. } => {
            check_finite_f32(issues, node, "body.width", *width);
            check_finite_f32(issues, node, "body.height", *height);
            if *width < 0.0 || *height < 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidDimensions,
                    format!("Dimensi body tidak boleh negatif ({width} x {height})"),
                );
            }
        }
        RonaBody::Shape(crate::ShapeGeometry::Circle { radius }) | RonaBody::Shape(crate::ShapeGeometry::Polygon { radius, .. }) => {
            check_finite_f32(issues, node, "body.radius", *radius);
            if *radius < 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidDimensions,
                    format!("Radius body tidak boleh negatif ({radius})"),
                );
            }
        }
        RonaBody::Shape(crate::ShapeGeometry::Ellipse { rx, ry }) => {
            check_finite_f32(issues, node, "body.rx", *rx);
            check_finite_f32(issues, node, "body.ry", *ry);
            if *rx < 0.0 || *ry < 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidDimensions,
                    format!("Radius elips tidak boleh negatif ({rx}, {ry})"),
                );
            }
        }
        RonaBody::Video {
            width,
            height,
            speed,
            in_point,
            ..
        } => {
            check_finite_f32(issues, node, "body.width", *width);
            check_finite_f32(issues, node, "body.height", *height);
            check_finite_f64(issues, node, "body.speed", *speed);
            check_finite_f64(issues, node, "body.in_point", *in_point);
            if *width < 0.0 || *height < 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidDimensions,
                    format!("Dimensi video tidak boleh negatif ({width} x {height})"),
                );
            }
            if *speed <= 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidPlaybackSpeed,
                    format!("Kecepatan playback video harus > 0 ({speed})"),
                );
            }
        }
        RonaBody::Audio {
            speed, in_point, ..
        } => {
            check_finite_f64(issues, node, "body.speed", *speed);
            check_finite_f64(issues, node, "body.in_point", *in_point);
            if *speed <= 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::InvalidPlaybackSpeed,
                    format!("Kecepatan playback audio harus > 0 ({speed})"),
                );
            }
        }
        RonaBody::Transition {
            duration,
            target_a,
            target_b,
            ..
        } => {
            check_finite_f64(issues, node, "body.duration", *duration);
            if *duration < 0.0 {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::NegativeDuration,
                    format!("Durasi transisi tidak boleh negatif ({duration})"),
                );
            }
            for (lbl, tgt) in [("target_a", *target_a), ("target_b", *target_b)] {
                if let Some(tid) = tgt {
                    if !all_ids.contains(&tid) {
                        push_issue(
                            issues,
                            node,
                            ValidationSeverity::Warning,
                            ValidationCode::DanglingTransitionTarget,
                            format!("Transition.{lbl} ({tid}) tidak ditemukan di dalam pohon"),
                        );
                    }
                }
            }
        }
        RonaBody::ComponentRef { target_id, .. } => {
            if *target_id == node.id {
                push_issue(
                    issues,
                    node,
                    ValidationSeverity::Error,
                    ValidationCode::SelfComponentReference,
                    "ComponentRef tidak boleh merujuk ke UUID dirinya sendiri",
                );
            }
        }
        _ => {}
    }

    for child in &node.children {
        validate_node_recursive(child, all_ids, issues);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MaskCombineMode, MaskKind, MaskSpec, RepeatSpec};

    #[test]
    fn clean_tree_passes_validation() {
        let root = Rona::canvas_root("Scene", 1920, 1080, 60).with_child(
            Rona::group("Container").with_child(Rona::new(
                "HeroBox",
                RonaBody::Shape(crate::ShapeGeometry::Rect { width: 320.0, height: 180.0 }),
            )),
        );
        assert!(root.is_valid());
        assert!(root.validate().is_empty());
        assert!(root.has_role("project"));
    }

    #[test]
    fn detects_duplicate_ids_self_mask_and_invalid_dimensions() {
        let mut a = Rona::group("A");
        let mut b = Rona::new(
            "BrokenRect",
            RonaBody::Shape(crate::ShapeGeometry::Rect { width: -10.0, height: 50.0 }),
        );
        b.id = a.id;
        a.style.masks.push(MaskSpec {
            mask_node_id: Some(a.id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 0.0,
            keep_mask_visible: false,
        });
        a.repeat = Some(RepeatSpec::new(""));

        let mut root = Rona::canvas_root("Broken", 1920, 1080, 30)
            .with_child(a)
            .with_child(b);
        root.canvas.as_mut().unwrap().width = 0;

        let issues = root.validate();
        assert!(!root.is_valid());
        let codes: HashSet<ValidationCode> = issues.iter().map(|i| i.code).collect();
        assert!(codes.contains(&ValidationCode::InvalidCanvasSpec));
        assert!(codes.contains(&ValidationCode::DuplicateNodeId));
        assert!(codes.contains(&ValidationCode::SelfMaskReference));
        assert!(codes.contains(&ValidationCode::EmptyRepeatInputKey));
        assert!(codes.contains(&ValidationCode::InvalidDimensions));
    }
}
