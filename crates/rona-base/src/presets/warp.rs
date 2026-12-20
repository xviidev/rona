//! Preset distorsi 2D (*Envelope Warp* ala Adobe Illustrator) yang menghasilkan
//! primitif `rona_core::WarpMesh` tanpa mengunci enum preset di `rona-core`.
//!
//! Seluruh parameter mengikuti konvensi:
//! - `bend`: `-1.0..=1.0` (kekuatan lengkungan utama)
//! - `h_distort`: `-1.0..=1.0` (distorsi perspektif horizontal)
//! - `v_distort`: `-1.0..=1.0` (distorsi perspektif vertikal)

use std::f32::consts::PI;

use rona_core::{Bindable, Vec2, WarpMesh};

fn build_4x4<F>(h_distort: f32, v_distort: f32, mut f: F) -> WarpMesh
where
    F: FnMut(f32, f32) -> Vec2,
{
    let hd = h_distort.clamp(-1.0, 1.0) * 0.35;
    let vd = v_distort.clamp(-1.0, 1.0) * 0.35;
    let mut points = Vec::with_capacity(16);
    for row in 0..4 {
        let v = row as f32 / 3.0;
        for col in 0..4 {
            let u = col as f32 / 3.0;
            let mut p = f(u, v);
            // Terapkan distorsi perspektif horizontal & vertikal halus di sekitar pusat (0.5, 0.5)
            let centered_x = p.x - 0.5;
            let centered_y = p.y - 0.5;
            let scale_y = (1.0 + hd * (u - 0.5) * 2.0).max(0.2);
            let scale_x = (1.0 + vd * (v - 0.5) * 2.0).max(0.2);
            p.x = 0.5 + centered_x * scale_x;
            p.y = 0.5 + centered_y * scale_y;
            points.push(p);
        }
    }
    WarpMesh {
        cols: 4,
        rows: 4,
        points,
        intensity: Bindable::Static(1.0),
    }
}

/// Melengkungkan seluruh objek membentuk busur (*Arc*).
pub fn arc(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let dx = u - 0.5;
        let arch_y = (1.0 - 4.0 * dx * dx) * (-b * 0.45);
        // Sisi atas ikut melebar/menyempit tipis seperti busur radial
        let spread_x = dx * (1.0 - (v - 0.5) * b * 0.32);
        Vec2::new(0.5 + spread_x, v + arch_y)
    })
}

/// Melengkungkan bagian atas & bawah serempak ke atas/bawah (*Arch*, vertikal tetap tegak).
pub fn arch(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let dx = u - 0.5;
        let dy = (1.0 - 4.0 * dx * dx) * (-b * 0.5);
        Vec2::new(u, v + dy)
    })
}

/// Hanya tepi atas yang melengkung, tepi bawah tetap datar (*Arc Upper*).
pub fn arc_upper(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let dx = u - 0.5;
        let dy = (1.0 - 4.0 * dx * dx) * (1.0 - v) * (-b * 0.55);
        Vec2::new(u, v + dy)
    })
}

/// Hanya tepi bawah yang melengkung, tepi atas tetap datar (*Arc Lower*).
pub fn arc_lower(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let dx = u - 0.5;
        let dy = (1.0 - 4.0 * dx * dx) * v * (b * 0.55);
        Vec2::new(u, v + dy)
    })
}

/// Gelombang bendera berkibar (*Flag*).
pub fn flag(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let dy = (u * 2.0 * PI).sin() * (-b * 0.35);
        Vec2::new(u, v + dy)
    })
}

/// Gelombang penuh horizontal & vertikal (*Wave*).
pub fn wave(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let dy = (u * 2.0 * PI).sin() * (-b * 0.28);
        let dx = (v * PI).sin() * (b * 0.08);
        Vec2::new(u + dx, v + dy)
    })
}

/// Menggembung di tengah atas & bawah (*Bulge*).
pub fn bulge(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let dx = u - 0.5;
        let bell = 1.0 - 4.0 * dx * dx;
        let scale_y = 1.0 + b * 0.65 * bell;
        Vec2::new(u, 0.5 + (v - 0.5) * scale_y)
    })
}

/// Bentuk ikan (*Fish*): mengembang di kiri lalu menyempit dan mengembang kembali di ekor kanan.
pub fn fish(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let envelope = (u * 1.5 * PI).sin() * b * 0.45;
        let scale_y = (1.0 + envelope).max(0.2);
        Vec2::new(u, 0.5 + (v - 0.5) * scale_y)
    })
}

/// Miring naik/turun mulus dari kiri ke kanan (*Rise*).
pub fn rise(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    let b = bend.clamp(-1.0, 1.0);
    build_4x4(h_distort, v_distort, |u, v| {
        let dy = (0.5 - u) * b * 0.55;
        Vec2::new(u, v + dy)
    })
}

/// Menjepit bagian tengah (*Squeeze*).
pub fn squeeze(bend: f32, h_distort: f32, v_distort: f32) -> WarpMesh {
    bulge(-bend, h_distort, v_distort)
}

/// Perspektif 4-sudut (`2×2` quad) — praktis untuk efek judul Star Wars / miring 3D.
pub fn perspective(h_distort: f32, v_distort: f32) -> WarpMesh {
    let hd = h_distort.clamp(-1.0, 1.0) * 0.35;
    let vd = v_distort.clamp(-1.0, 1.0) * 0.35;
    let top_inset = vd.max(0.0);
    let bot_inset = (-vd).max(0.0);
    let left_inset = hd.max(0.0);
    let right_inset = (-hd).max(0.0);
    WarpMesh {
        cols: 2,
        rows: 2,
        points: vec![
            Vec2::new(top_inset, left_inset),
            Vec2::new(1.0 - top_inset, right_inset),
            Vec2::new(bot_inset, 1.0 - left_inset),
            Vec2::new(1.0 - bot_inset, 1.0 - right_inset),
        ],
        intensity: Bindable::Static(1.0),
    }
}

/// Mengurai nama preset warp (`arc`, `arch`, `arc_upper`, `arc_lower`, `flag`, `wave`, `bulge`,
/// `fish`, `rise`, `squeeze`, `perspective`) menjadi `WarpMesh`.
pub fn resolve(preset: &str, bend: f32, h_distort: f32, v_distort: f32) -> Option<WarpMesh> {
    let key = preset.trim().to_ascii_lowercase();
    let stripped = key.strip_prefix("base:").unwrap_or(&key);
    match stripped {
        "arc" => Some(arc(bend, h_distort, v_distort)),
        "arch" => Some(arch(bend, h_distort, v_distort)),
        "arc_upper" => Some(arc_upper(bend, h_distort, v_distort)),
        "arc_lower" => Some(arc_lower(bend, h_distort, v_distort)),
        "flag" => Some(flag(bend, h_distort, v_distort)),
        "wave" => Some(wave(bend, h_distort, v_distort)),
        "bulge" => Some(bulge(bend, h_distort, v_distort)),
        "fish" => Some(fish(bend, h_distort, v_distort)),
        "rise" => Some(rise(bend, h_distort, v_distort)),
        "squeeze" => Some(squeeze(bend, h_distort, v_distort)),
        "perspective" => Some(perspective(h_distort, v_distort)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_all_warp_presets_as_valid_meshes() {
        for key in [
            "arc",
            "arch",
            "arc_upper",
            "arc_lower",
            "flag",
            "wave",
            "bulge",
            "fish",
            "rise",
            "squeeze",
            "perspective",
        ] {
            let mesh = resolve(key, 0.5, 0.1, -0.1).expect("preset must resolve");
            assert!(mesh.is_valid(), "preset {key} must be valid");
            let pt = mesh.eval(0.5, 0.5, 1.0);
            assert!(pt.x.is_finite() && pt.y.is_finite());
        }
        assert!(resolve("none", 0.5, 0.0, 0.0).is_none());
    }
}
