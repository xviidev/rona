//! Generator preset animasi bawaan (`base:*`) yang menghasilkan `rona_core::Animation`
//! berbasis *per-property `Track`* standar (bukan enum hardcoded di `rona-core`).

pub mod easing;
pub mod text_path;
pub mod warp;

use rona_core::{prop, Animation, Track, TrackKeyframe};

/// Fade in opacity (`0.0 -> 1.0`) selama `duration` detik sejak awal node.
pub fn fade_in(duration: f64) -> Animation {
    Animation::new().with_track(
        prop::STYLE_OPACITY,
        Track::from_keyframes([
            TrackKeyframe::new(0.0, 0.0_f32).with_easing(easing::ease_out_cubic()),
            TrackKeyframe::new(duration.max(0.0), 1.0_f32),
        ]),
    )
}

/// Fade out opacity (`1.0 -> 0.0`) selama `duration` detik sebelum akhir node (`from_end = true`).
pub fn fade_out(duration: f64) -> Animation {
    Animation::new().with_track(
        prop::STYLE_OPACITY,
        Track::from_keyframes([
            TrackKeyframe::new(duration.max(0.0), 1.0_f32)
                .with_from_end(true)
                .with_easing(easing::ease_in_cubic()),
            TrackKeyframe::new(0.0, 0.0_f32).with_from_end(true),
        ]),
    )
}

/// Pop in elastis (`scale 0.6 -> 1.0` + `opacity 0.0 -> 1.0`).
pub fn pop_in(duration: f64) -> Animation {
    let d = duration.max(0.0);
    Animation::new()
        .with_track(
            prop::TRANSFORM_SCALE_X,
            Track::from_keyframes([
                TrackKeyframe::new(0.0, 0.6_f32).with_easing(easing::ease_out_back()),
                TrackKeyframe::new(d, 1.0_f32),
            ]),
        )
        .with_track(
            prop::TRANSFORM_SCALE_Y,
            Track::from_keyframes([
                TrackKeyframe::new(0.0, 0.6_f32).with_easing(easing::ease_out_back()),
                TrackKeyframe::new(d, 1.0_f32),
            ]),
        )
        .with_track(
            prop::STYLE_OPACITY,
            Track::from_keyframes([
                TrackKeyframe::new(0.0, 0.0_f32).with_easing(easing::ease_out()),
                TrackKeyframe::new(d * 0.6, 1.0_f32),
            ]),
        )
}

/// Slide in dari offset `(dx, dy)` menuju `(target_x, target_y)`.
pub fn slide_in(target_x: f32, target_y: f32, dx: f32, dy: f32, duration: f64) -> Animation {
    let d = duration.max(0.0);
    Animation::new()
        .with_track(
            prop::FRAME_X,
            Track::from_keyframes([
                TrackKeyframe::new(0.0, target_x + dx).with_easing(easing::ease_out_cubic()),
                TrackKeyframe::new(d, target_x),
            ]),
        )
        .with_track(
            prop::FRAME_Y,
            Track::from_keyframes([
                TrackKeyframe::new(0.0, target_y + dy).with_easing(easing::ease_out_cubic()),
                TrackKeyframe::new(d, target_y),
            ]),
        )
        .with_track(
            prop::STYLE_OPACITY,
            Track::from_keyframes([
                TrackKeyframe::new(0.0, 0.0_f32).with_easing(easing::ease_out()),
                TrackKeyframe::new(d * 0.5, 1.0_f32),
            ]),
        )
}
