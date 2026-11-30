#![cfg(feature = "ffmpeg-cli")]

use rona_reel::{ReelWorkspace, VideoExporter};
use std::path::PathBuf;

#[test]
fn test_hardware_video_export_benchmark() {
    let ws = ReelWorkspace::default();
    let duration = 5.0; // 5 detik = 150 frames pada 30 FPS (1080x1920)
    let output_file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("benchmark_render.mp4");

    println!("============================================================");
    println!("MEMULAI BENCHMARK RONA HARDWARE ACCELERATED VIDEO EXPORT");
    println!("Target: 1080x1920 (Full HD 9:16) @ 30 FPS, Durasi: 5.0 detik (150 frame)");
    println!("============================================================");

    let stats = VideoExporter::export_rona_mp4(&ws.root, duration, &output_file, |curr, total, elapsed| {
        if curr % 30 == 0 || curr == total {
            let progress = (curr as f64 / total as f64) * 100.0;
            let current_fps = curr as f64 / elapsed.max(0.001);
            println!(
                "Progress: {:3}/{} frame ({:5.1}%) | Waktu: {:.2}s | Kecepatan: {:.1} FPS",
                curr, total, progress, elapsed, current_fps
            );
        }
    })
    .expect("Ekspor video FFmpeg gagal");

    println!("============================================================");
    println!("HASIL BENCHMARK RONA EXPORTER:");
    println!("Encoder Terpilih : {}", stats.encoder_used);
    println!("Total Frame      : {}", stats.total_frames);
    println!("Total Waktu      : {:.3} detik", stats.elapsed_seconds);
    println!("Render Kecepatan : {:.1} FPS ({}x Realtime)", stats.fps, stats.fps / 30.0);
    println!("Berkas Output    : {:?}", output_file);
    
    let metadata = std::fs::metadata(&output_file).expect("File MP4 tidak ditemukan");
    println!("Ukuran Berkas MP4: {} KB", metadata.len() / 1024);
    println!("============================================================");

    assert_eq!(stats.total_frames, 150);
    assert!(stats.elapsed_seconds > 0.0);
    assert!(metadata.len() > 1000);

    // Hapus file setelah test selesai
    let _ = std::fs::remove_file(output_file);
}

#[test]
fn test_keyframed_video_and_transition_export_benchmark() {
    let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let vid_a = tmp.join("kf_tr_clip_a.mp4");
    let vid_b = tmp.join("kf_tr_clip_b.mp4");
    let out_mp4 = tmp.join("kf_tr_out.mp4");

    for (path, color) in [(&vid_a, "0x2563eb"), (&vid_b, "0xdc2626")] {
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={}:s=1080x1920:r=30:d=2.0", color),
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("Gagal membuat video sintetis FFmpeg");
        assert!(status.success());
    }

    let aid_a = uuid::Uuid::new_v4();
    let aid_b = uuid::Uuid::new_v4();
    let mut ws = ReelWorkspace::default();
    let mut c1 = rona_reel::new_video_clip("Clip A", Some(aid_a), 2.0);
    rona_reel::upsert_clip_keyframe(&mut c1, 0.0, 1.0, 0.0, 0.0, 1.0);
    rona_reel::upsert_clip_keyframe(&mut c1, 2.0, 1.25, 30.0, -40.0, 1.0);
    let id_a = ws.add_clip(1, c1);

    let c2 = rona_reel::new_video_clip("Clip B", Some(aid_b), 2.0);
    let id_b = ws.add_clip(1, c2);

    rona_reel::set_boundary_transition(
        &mut ws,
        id_a,
        id_b,
        2.0,
        "Crossfade",
        rona_core::TransitionKind::Crossfade,
        0.8,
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
        1080,
        1920,
        30,
        &out_mp4,
        |_, _, _| {},
    )
    .expect("Ekspor keyframe + transisi gagal");

    println!(
        "KEYFRAME + TRANSITION BENCHMARK: {} frame dalam {:.2}s ({:.1} FPS) via {}",
        stats.total_frames, stats.elapsed_seconds, stats.fps, stats.encoder_used
    );

    let meta = std::fs::metadata(&out_mp4).expect("Output MP4 hilang");
    assert_eq!(stats.total_frames, 150);
    assert!(meta.len() > 1000);

    let _ = std::fs::remove_file(vid_a);
    let _ = std::fs::remove_file(vid_b);
    let _ = std::fs::remove_file(out_mp4);
}
