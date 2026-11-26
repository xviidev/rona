use rona_core::RonaProject;
use rona_reel::VideoExporter;
use std::path::PathBuf;

#[test]
fn test_hardware_video_export_benchmark() {
    let project = RonaProject::default();
    let duration = 5.0; // 5 detik = 150 frames pada 30 FPS (1080x1920)
    let output_file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("benchmark_render.mp4");

    println!("============================================================");
    println!("MEMULAI BENCHMARK RONA HARDWARE ACCELERATED VIDEO EXPORT");
    println!("Target: 1080x1920 (Full HD 9:16) @ 30 FPS, Durasi: 5.0 detik (150 frame)");
    println!("============================================================");

    let stats = VideoExporter::export_mp4(&project, duration, &output_file, |curr, total, elapsed| {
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
