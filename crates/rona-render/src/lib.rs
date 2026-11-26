use rona_core::RonaProject;

pub struct RenderEngine {
    pub width: u32,
    pub height: u32,
}

impl RenderEngine {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub fn render_frame(&self, project: &RonaProject, timestamp: f64) -> Vec<u8> {
        let mut buffer = vec![0u8; (self.width * self.height * 4) as usize];
        self.render_frame_into(&mut buffer, project, timestamp);
        buffer
    }

    pub fn clear_canvas(&self, buffer: &mut [u8], r: u8, g: u8, b: u8, a: u8) {
        for chunk in buffer.chunks_exact_mut(4) {
            chunk[0] = r;
            chunk[1] = g;
            chunk[2] = b;
            chunk[3] = a;
        }
    }

    /// Menggambar frame video/foto sumber ke atas kanvas dengan aspect ratio contain dan penskalaan
    pub fn blit_source_frame(
        &self,
        target_buf: &mut [u8],
        src_buf: &[u8],
        src_w: u32,
        src_h: u32,
        scale: f32,
        opacity: f32,
    ) {
        if src_w == 0 || src_h == 0 {
            return;
        }

        // Hitung skala aspect ratio fit/contain
        let fit_scale = ((self.width as f32 / src_w as f32).min(self.height as f32 / src_h as f32)) * scale.max(0.01);
        let dst_w = ((src_w as f32 * fit_scale).round() as u32).min(self.width * 2);
        let dst_h = ((src_h as f32 * fit_scale).round() as u32).min(self.height * 2);

        // Posisi tengah kanvas
        let offset_x = (self.width as i32 - dst_w as i32) / 2;
        let offset_y = (self.height as i32 - dst_h as i32) / 2;

        let alpha_factor = opacity.clamp(0.0, 1.0);

        for target_y in 0..self.height {
            let src_coord_y = (target_y as i32) - offset_y;
            if src_coord_y < 0 || src_coord_y >= dst_h as i32 {
                continue;
            }

            let sample_y = ((src_coord_y as f32 / dst_h as f32) * src_h as f32).min(src_h as f32 - 1.0) as u32;
            let target_row = (target_y * self.width * 4) as usize;
            let src_row = (sample_y * src_w * 4) as usize;

            for target_x in 0..self.width {
                let src_coord_x = (target_x as i32) - offset_x;
                if src_coord_x < 0 || src_coord_x >= dst_w as i32 {
                    continue;
                }

                let sample_x = ((src_coord_x as f32 / dst_w as f32) * src_w as f32).min(src_w as f32 - 1.0) as u32;
                let target_idx = target_row + (target_x * 4) as usize;
                let src_idx = src_row + (sample_x * 4) as usize;

                if src_idx + 3 < src_buf.len() && target_idx + 3 < target_buf.len() {
                    let s_r = src_buf[src_idx];
                    let s_g = src_buf[src_idx + 1];
                    let s_b = src_buf[src_idx + 2];
                    let s_a = (src_buf[src_idx + 3] as f32 / 255.0) * alpha_factor;

                    if s_a >= 0.999 {
                        target_buf[target_idx] = s_r;
                        target_buf[target_idx + 1] = s_g;
                        target_buf[target_idx + 2] = s_b;
                        target_buf[target_idx + 3] = 255;
                    } else if s_a > 0.001 {
                        let inv_a = 1.0 - s_a;
                        let d_r = target_buf[target_idx] as f32;
                        let d_g = target_buf[target_idx + 1] as f32;
                        let d_b = target_buf[target_idx + 2] as f32;

                        target_buf[target_idx] = (s_r as f32 * s_a + d_r * inv_a).round() as u8;
                        target_buf[target_idx + 1] = (s_g as f32 * s_a + d_g * inv_a).round() as u8;
                        target_buf[target_idx + 2] = (s_b as f32 * s_a + d_b * inv_a).round() as u8;
                        target_buf[target_idx + 3] = 255;
                    }
                }
            }
        }
    }

    pub fn render_frame_into(&self, buffer: &mut [u8], _project: &RonaProject, timestamp: f64) {
        // Bersihkan canvas ke dark zinc
        self.clear_canvas(buffer, 18, 18, 20, 255);

        let cycle = (timestamp * 0.5) % 1.0;
        let bar_y = ((self.height as f64) * cycle) as u32;
        let bar_height = 16u32;

        for y in bar_y..(bar_y + bar_height).min(self.height) {
            let row_start = (y * self.width * 4) as usize;
            for x in 0..self.width {
                let offset = row_start + (x * 4) as usize;
                // Indigo accent (#6366f1)
                buffer[offset] = 99;
                buffer[offset + 1] = 102;
                buffer[offset + 2] = 241;
                buffer[offset + 3] = 255;
            }
        }
    }
}
