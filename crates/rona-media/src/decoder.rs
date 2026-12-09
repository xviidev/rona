use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct VideoDecoder;

impl VideoDecoder {
    /// Mengekstrak satu frame mentah RGBA pada timestamp tertentu langsung melalui pipe stdout FFmpeg
    pub fn decode_frame_at<P: AsRef<Path>>(
        video_path: P,
        timestamp_sec: f64,
        target_width: u32,
        target_height: u32,
    ) -> Result<Vec<u8>, std::io::Error> {
        let vf = format!(
            "scale={}:{}:force_original_aspect_ratio=decrease,format=rgba,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=0x00000000",
            target_width, target_height, target_width, target_height
        );
        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-probesize").arg("32768")
            .arg("-analyzeduration").arg("0")
            .arg("-fflags").arg("+nobuffer")
            .arg("-threads").arg("2")
            .arg("-ss").arg(format!("{:.3}", timestamp_sec.max(0.0)))
            .arg("-i").arg(video_path.as_ref())
            .arg("-an").arg("-sn").arg("-dn")
            .arg("-vframes").arg("1")
            .arg("-vf").arg(&vf)
            .arg("-f").arg("rawvideo")
            .arg("-pix_fmt").arg("rgba")
            .arg("-")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn()?;

        let mut stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "Gagal membuka pipe stdout FFmpeg",
                ));
            }
        };

        let expected_size = (target_width * target_height * 4) as usize;
        let mut buffer = vec![0u8; expected_size];
        if let Err(e) = stdout.read_exact(&mut buffer) {
            drop(stdout);
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }

        drop(stdout);
        let _ = child.wait();
        Ok(buffer)
    }
}
