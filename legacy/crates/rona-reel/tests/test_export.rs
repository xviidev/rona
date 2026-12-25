use rona_media::{VideoEncodeConfig, VideoPixelFormat, VideoQualityPreset};
use rona_reel::{ReelWorkspace, VideoExporter};
use std::path::PathBuf;

#[test]
fn test_hardware_video_export_benchmark() {
    let ws = ReelWorkspace::default();
    let duration = 2.0; // 2 detik = 60 frames pada 30 FPS (1080x1920)
    let output_file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("benchmark_render.mp4");

    let stats = VideoExporter::export_rona_mp4(&ws.root, duration, &output_file, |_, _, _| {})
        .expect("Ekspor video melalui MediaBackend gagal");

    let metadata = std::fs::metadata(&output_file).expect("File MP4 tidak ditemukan");
    assert_eq!(stats.total_frames, 60);
    assert!(stats.elapsed_seconds > 0.0);
    assert!(metadata.len() > 1000);

    let _ = std::fs::remove_file(output_file);
}

#[test]
fn test_keyframed_video_and_transition_export_benchmark() {
    let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let vid_a = tmp.join("kf_tr_clip_a.mp4");
    let vid_b = tmp.join("kf_tr_clip_b.mp4");
    let out_mp4 = tmp.join("kf_tr_out.mp4");

    let backend = rona_media::active_backend().expect("MediaBackend aktif harus tersedia");
    for (path, rgba) in [
        (&vid_a, [0x25u8, 0x63, 0xeb, 0xff]),
        (&vid_b, [0xdcu8, 0x26, 0x26, 0xff]),
    ] {
        let cfg = VideoEncodeConfig::new(320, 180, 15).with_quality(VideoQualityPreset::Draft);
        let mut sink = backend
            .open_encode_sink(path, &cfg)
            .expect("Gagal membuka sink untuk video sintetis");
        let mut frame = vec![0u8; 320 * 180 * 4];
        for px in frame.chunks_exact_mut(4) {
            px.copy_from_slice(&rgba);
        }
        for i in 0..15u32 {
            sink.write_video_frame(i, i as f64 / 15.0, &frame, VideoPixelFormat::Rgba8)
                .unwrap();
        }
        sink.finish().unwrap();
    }

    let aid_a = uuid::Uuid::new_v4();
    let aid_b = uuid::Uuid::new_v4();
    let mut ws = ReelWorkspace::default();
    let mut c1 = rona_reel::new_video_clip("Clip A", Some(aid_a), 1.0);
    rona_reel::upsert_clip_keyframe(&mut c1, 0.0, 1.0, 0.0, 0.0, 1.0);
    rona_reel::upsert_clip_keyframe(&mut c1, 1.0, 1.25, 30.0, -40.0, 1.0);
    let id_a = ws.add_clip(1, c1);

    let c2 = rona_reel::new_video_clip("Clip B", Some(aid_b), 1.0);
    let id_b = ws.add_clip(1, c2);

    rona_reel::set_boundary_transition(
        &mut ws,
        id_a,
        id_b,
        1.0,
        "Crossfade",
        rona_core::TransitionKind::Crossfade,
        0.4,
        0.0,
        rona_core::EasingKind::EaseInOut,
    );
    ws.recalculate_duration();

    let mut assets = std::collections::HashMap::new();
    assets.insert(aid_a, vid_a.clone());
    assets.insert(aid_b, vid_b.clone());

    let stats = VideoExporter::export_workspace_mp4(
        &ws,
        &assets,
        &[],
        320,
        180,
        15,
        &out_mp4,
        |_, _, _| {},
    )
    .expect("Ekspor keyframe + transisi gagal");

    let meta = std::fs::metadata(&out_mp4).expect("File output MP4 tidak ditemukan");
    assert!(stats.total_frames >= 15);
    assert!(meta.len() > 1000);

    let _ = std::fs::remove_file(vid_a);
    let _ = std::fs::remove_file(vid_b);
    let _ = std::fs::remove_file(out_mp4);
}
