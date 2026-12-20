//! Preset kurva easing bawaan Rona (`base:*`) di atas 5 primitif `rona_core::EasingKind`
//! (`Linear`, `Hold`, `CubicBezier`, `Steps`, `Spring`).
//!
//! Karena seluruh preset menghasilkan primitif matematika murni, file `.rona` tetap 100%
//! portabel dan forward-compatible tanpa harus menyentuh schema `rona-core` saat menambah preset baru.

use rona_core::EasingKind;

/// Deskriptor satu preset kurva easing bawaan (`base:*`).
#[derive(Debug, Clone)]
pub struct EasingPreset {
    pub id: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub easing: EasingKind,
}

pub const fn linear() -> EasingKind {
    EasingKind::Linear
}

pub const fn hold() -> EasingKind {
    EasingKind::Hold
}

pub const fn ease_in() -> EasingKind {
    EasingKind::CubicBezier([0.42, 0.0, 1.0, 1.0])
}

pub const fn ease_out() -> EasingKind {
    EasingKind::CubicBezier([0.0, 0.0, 0.58, 1.0])
}

pub const fn ease_in_out() -> EasingKind {
    EasingKind::CubicBezier([0.42, 0.0, 0.58, 1.0])
}

pub const fn ease_in_cubic() -> EasingKind {
    EasingKind::CubicBezier([0.32, 0.0, 0.67, 0.0])
}

pub const fn ease_out_cubic() -> EasingKind {
    EasingKind::CubicBezier([0.33, 1.0, 0.68, 1.0])
}

pub const fn ease_in_out_cubic() -> EasingKind {
    EasingKind::CubicBezier([0.65, 0.0, 0.35, 1.0])
}

pub const fn ease_in_back() -> EasingKind {
    EasingKind::CubicBezier([0.36, 0.0, 0.66, -0.56])
}

pub const fn ease_out_back() -> EasingKind {
    EasingKind::CubicBezier([0.34, 1.56, 0.64, 1.0])
}

pub const fn ease_in_out_back() -> EasingKind {
    EasingKind::CubicBezier([0.68, -0.6, 0.32, 1.6])
}

pub const fn expo_out() -> EasingKind {
    EasingKind::CubicBezier([0.16, 1.0, 0.3, 1.0])
}

pub const fn spring() -> EasingKind {
    EasingKind::Spring {
        stiffness: 180.0,
        damping: 14.0,
        mass: 1.0,
    }
}

pub const fn spring_bouncy() -> EasingKind {
    EasingKind::Spring {
        stiffness: 260.0,
        damping: 10.0,
        mass: 1.0,
    }
}

pub const fn steps(count: u32, jump_start: bool) -> EasingKind {
    EasingKind::Steps { count, jump_start }
}

/// Seluruh daftar preset kurva bawaan `base:*`.
pub fn all() -> Vec<EasingPreset> {
    vec![
        EasingPreset { id: "base:linear", key: "linear", label: "Linear", easing: linear() },
        EasingPreset { id: "base:ease_in", key: "ease_in", label: "Ease In", easing: ease_in() },
        EasingPreset { id: "base:ease_out", key: "ease_out", label: "Ease Out", easing: ease_out() },
        EasingPreset { id: "base:ease_in_out", key: "ease_in_out", label: "Ease In Out", easing: ease_in_out() },
        EasingPreset { id: "base:ease_in_cubic", key: "ease_in_cubic", label: "Cubic In", easing: ease_in_cubic() },
        EasingPreset { id: "base:ease_out_cubic", key: "ease_out_cubic", label: "Smooth Out", easing: ease_out_cubic() },
        EasingPreset { id: "base:ease_in_out_cubic", key: "ease_in_out_cubic", label: "Cubic In Out", easing: ease_in_out_cubic() },
        EasingPreset { id: "base:expo_out", key: "expo_out", label: "Expo Out", easing: expo_out() },
        EasingPreset { id: "base:ease_in_back", key: "ease_in_back", label: "Anticipate", easing: ease_in_back() },
        EasingPreset { id: "base:ease_out_back", key: "ease_out_back", label: "Overshoot", easing: ease_out_back() },
        EasingPreset { id: "base:ease_in_out_back", key: "ease_in_out_back", label: "Back In Out", easing: ease_in_out_back() },
        EasingPreset { id: "base:spring", key: "spring", label: "Spring", easing: spring() },
        EasingPreset { id: "base:spring_bouncy", key: "spring_bouncy", label: "Bouncy Spring", easing: spring_bouncy() },
        EasingPreset { id: "base:hold", key: "hold", label: "Hold (Step)", easing: hold() },
    ]
}

/// Mengurai nama preset (`"base:ease_in_out"` maupun shorthand `"ease_in_out"`) menjadi primitif `EasingKind`.
pub fn resolve(name: &str) -> Option<EasingKind> {
    let key = name.trim().to_ascii_lowercase();
    let stripped = key.strip_prefix("base:").unwrap_or(&key);
    match stripped {
        "linear" => Some(linear()),
        "hold" | "step" => Some(hold()),
        "ease_in" | "ease_in_quad" => Some(ease_in()),
        "ease_out" | "ease_out_quad" => Some(ease_out()),
        "ease_in_out" | "ease_in_out_quad" => Some(ease_in_out()),
        "ease_in_cubic" => Some(ease_in_cubic()),
        "ease_out_cubic" => Some(ease_out_cubic()),
        "ease_in_out_cubic" => Some(ease_in_out_cubic()),
        "expo_out" | "ease_out_expo" => Some(expo_out()),
        "ease_in_back" => Some(ease_in_back()),
        "ease_out_back" => Some(ease_out_back()),
        "ease_in_out_back" => Some(ease_in_out_back()),
        "spring" => Some(spring()),
        "spring_bouncy" | "ease_out_bounce" | "ease_out_elastic" => Some(spring_bouncy()),
        _ => None,
    }
}

fn approx_bezier(a: [f32; 4], b: [f32; 4]) -> bool {
    (a[0] - b[0]).abs() < 1e-3
        && (a[1] - b[1]).abs() < 1e-3
        && (a[2] - b[2]).abs() < 1e-3
        && (a[3] - b[3]).abs() < 1e-3
}

/// Memetakan primitif `EasingKind` kembali ke kunci preset kanonik untuk highlight UI.
pub fn label_key(easing: &EasingKind) -> &'static str {
    match easing {
        EasingKind::Linear => "linear",
        EasingKind::Hold => "hold",
        EasingKind::Steps { .. } => "hold",
        EasingKind::Spring { .. } => "spring",
        EasingKind::CubicBezier(pts) => {
            for preset in all() {
                if let EasingKind::CubicBezier(p) = preset.easing {
                    if approx_bezier(*pts, p) {
                        return preset.key;
                    }
                }
            }
            "ease_in_out"
        }
    }
}
