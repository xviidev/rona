/// Matriks affine 2D `[a, b, c, d, tx, ty]` (`x' = a*x + c*y + tx`, `y' = b*x + d*y + ty`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Mat2D {
    pub(super) a: f64,
    pub(super) b: f64,
    pub(super) c: f64,
    pub(super) d: f64,
    pub(super) tx: f64,
    pub(super) ty: f64,
}

impl Mat2D {
    pub(super) fn identity() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }

    pub(super) fn from_trs(
        x: f32,
        y: f32,
        rot_deg: f32,
        skew_x_deg: f32,
        skew_y_deg: f32,
        scale_x: f32,
        scale_y: f32,
    ) -> Self {
        let r = (rot_deg as f64).to_radians();
        let (sr, cr) = r.sin_cos();
        let kx = (skew_x_deg as f64).to_radians().tan();
        let ky = (skew_y_deg as f64).to_radians().tan();
        let sx = scale_x as f64;
        let sy = scale_y as f64;
        // R * Skew * S
        let m00 = (cr - sr * ky) * sx;
        let m10 = (sr + cr * ky) * sx;
        let m01 = (cr * kx - sr) * sy;
        let m11 = (sr * kx + cr) * sy;
        Self {
            a: m00,
            b: m10,
            c: m01,
            d: m11,
            tx: x as f64,
            ty: y as f64,
        }
    }

    pub(super) fn mul(&self, rhs: &Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            tx: self.a * rhs.tx + self.c * rhs.ty + self.tx,
            ty: self.b * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    pub(super) fn transform_point(&self, x: f32, y: f32) -> [f32; 2] {
        let xf = x as f64;
        let yf = y as f64;
        [
            (self.a * xf + self.c * yf + self.tx) as f32,
            (self.b * xf + self.d * yf + self.ty) as f32,
        ]
    }

    pub(super) fn inverse(&self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() <= 1e-12 {
            return None;
        }
        let inv_det = 1.0 / det;
        let a = self.d * inv_det;
        let b = -self.b * inv_det;
        let c = -self.c * inv_det;
        let d = self.a * inv_det;
        let tx = -(a * self.tx + c * self.ty);
        let ty = -(b * self.tx + d * self.ty);
        Some(Self { a, b, c, d, tx, ty })
    }

    pub(super) fn to_array(&self) -> [f32; 6] {
        [
            self.a as f32,
            self.b as f32,
            self.c as f32,
            self.d as f32,
            self.tx as f32,
            self.ty as f32,
        ]
    }

    pub(super) fn is_pure_translation(&self) -> bool {
        (self.a - 1.0).abs() < 1e-9
            && self.b.abs() < 1e-9
            && self.c.abs() < 1e-9
            && (self.d - 1.0).abs() < 1e-9
    }

    pub(super) fn decompose(&self) -> (f32, f32, f32, f32, f32, f32, f32) {
        // Pure Y-skew (no rotation/X-skew): preserve skew_y cleanly for exact roundtrip.
        if self.c.abs() < 1e-9 && self.b.abs() > 1e-9 && self.a.abs() > 1e-9 && self.d.abs() > 1e-9 {
            let skew_y = (self.b / self.a).atan().to_degrees() as f32;
            return (
                self.tx as f32,
                self.ty as f32,
                self.a as f32,
                self.d as f32,
                0.0_f32,
                0.0_f32,
                skew_y,
            );
        }

        let mut sx = self.a.hypot(self.b);
        if sx <= 1e-9 {
            let sy = self.c.hypot(self.d);
            return (
                self.tx as f32,
                self.ty as f32,
                0.0_f32,
                sy as f32,
                0.0_f32,
                0.0_f32,
                0.0_f32,
            );
        }

        let det = self.a * self.d - self.b * self.c;
        if det < 0.0 {
            let rot_pos = self.b.atan2(self.a);
            let rot_neg = (-self.b).atan2(-self.a);
            if rot_neg.abs() < rot_pos.abs() {
                sx = -sx;
            }
        }

        let rot_rad = (self.b / sx).atan2(self.a / sx);
        let (sr, cr) = rot_rad.sin_cos();
        let u0 = cr * self.c + sr * self.d;
        let u1 = -sr * self.c + cr * self.d;
        let sy = u1;
        let skew_x = if u1.abs() > 1e-9 {
            (u0 / u1).atan().to_degrees() as f32
        } else {
            0.0_f32
        };

        (
            self.tx as f32,
            self.ty as f32,
            sx as f32,
            sy as f32,
            rot_rad.to_degrees() as f32,
            skew_x,
            0.0_f32,
        )
    }
}
