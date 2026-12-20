//! Preset kurva SVG untuk `Text on Path` (`base:*`) di atas primitif `rona_core::TextPathSpec`.
//!
//! Seluruh bentuk populer (lingkaran, busur atas/bawah, gelombang, spiral) dihasilkan
//! sebagai path SVG `d` murni berpusat di `(0, 0)` tanpa mengunci enum di `rona-core`.

use std::f32::consts::PI;

/// Lingkaran penuh berpusat di `(0, 0)` dimulai dari atas (jam 12) searah jarum jam.
pub fn circle(radius: f32) -> String {
    let r = radius.clamp(24.0, 2000.0);
    // Empat segmen kubik Bezier presisi tinggi (kappa = 0.55228475)
    let k = r * 0.552_284_75;
    format!(
        "M 0 {:.2} C {:.2} {:.2} {:.2} {:.2} {:.2} 0 C {:.2} {:.2} {:.2} {:.2} 0 {:.2} C {:.2} {:.2} {:.2} {:.2} {:.2} 0 C {:.2} {:.2} {:.2} {:.2} 0 {:.2}",
        -r,
        k, -r, r, -k, r,
        r, k, k, r, r,
        -k, r, -r, k, -r,
        -r, -k, -k, -r, -r,
    )
}

/// Busur melengkung (`upward = true` melengkung ke atas seperti pelangi; `false` melengkung ke bawah).
pub fn arc(radius: f32, sweep_deg: f32, upward: bool) -> String {
    let r = radius.clamp(30.0, 2000.0);
    let sweep = sweep_deg.clamp(20.0, 340.0).to_radians();
    let half = sweep * 0.5;
    let steps = 24usize;
    let mut d = String::with_capacity(steps * 24);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = if upward {
            -PI * 0.5 - half + sweep * t
        } else {
            PI * 0.5 + half - sweep * t
        };
        let x = r * angle.cos();
        let y = r * angle.sin();
        if i == 0 {
            d.push_str(&format!("M {:.2} {:.2}", x, y));
        } else {
            d.push_str(&format!(" L {:.2} {:.2}", x, y));
        }
    }
    d
}

/// Gelombang sinus halus horizontal berpusat di `(0, 0)`.
pub fn wave(width: f32, amplitude: f32, cycles: f32) -> String {
    let w = width.clamp(80.0, 3000.0);
    let amp = amplitude.clamp(-400.0, 400.0);
    let cyc = cycles.clamp(0.5, 6.0);
    let steps = 48usize;
    let mut d = String::with_capacity(steps * 22);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = (t - 0.5) * w;
        let y = (t * cyc * 2.0 * PI).sin() * amp;
        if i == 0 {
            d.push_str(&format!("M {:.2} {:.2}", x, y));
        } else {
            d.push_str(&format!(" L {:.2} {:.2}", x, y));
        }
    }
    d
}

/// Spiral Archimedes dari dalam ke luar berpusat di `(0, 0)`.
pub fn spiral(max_radius: f32, turns: f32) -> String {
    let r_max = max_radius.clamp(40.0, 1500.0);
    let r_min = (r_max * 0.22).max(18.0);
    let total_angle = turns.clamp(0.75, 4.0) * 2.0 * PI;
    let steps = 72usize;
    let mut d = String::with_capacity(steps * 22);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = -PI * 0.5 + t * total_angle;
        let r = r_min + (r_max - r_min) * t;
        let x = r * angle.cos();
        let y = r * angle.sin();
        if i == 0 {
            d.push_str(&format!("M {:.2} {:.2}", x, y));
        } else {
            d.push_str(&format!(" L {:.2} {:.2}", x, y));
        }
    }
    d
}

/// Mengurai nama preset (`circle`, `arc_up`, `arc_down`, `wave`, `spiral`) menjadi string SVG path `d`.
pub fn resolve(preset: &str, radius: f32, amplitude: f32) -> Option<String> {
    let key = preset.trim().to_ascii_lowercase();
    let stripped = key.strip_prefix("base:").unwrap_or(&key);
    match stripped {
        "circle" | "badge" => Some(circle(radius)),
        "arc" | "arc_up" | "rainbow" => Some(arc(radius, 140.0, true)),
        "arc_down" | "smile" => Some(arc(radius, 140.0, false)),
        "wave" => Some(wave(radius * 2.6, amplitude, 1.5)),
        "spiral" => Some(spiral(radius, 1.75)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_all_text_path_presets() {
        for key in ["circle", "arc_up", "arc_down", "wave", "spiral"] {
            let d = resolve(key, 180.0, 42.0).expect("preset must resolve");
            assert!(d.starts_with("M "), "preset {key} should start with M");
        }
        assert!(resolve("none", 180.0, 42.0).is_none());
    }
}
