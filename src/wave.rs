use crate::vec::Vec2;

/// Fraction of the disk gravitational scale carried by the spiral arm potential.
pub const SPIRAL_AMPLITUDE: f32 = 0.045;
/// Fraction of the disk gravitational scale carried by the central bar potential.
pub const BAR_AMPLITUDE: f32 = 0.40;

/// Parameters of one galaxy's rotating density-wave potential.
///
/// The potential is a standing spiral (and optional bar) pattern that rotates
/// rigidly at `pattern_speed`, while the stars orbit through it differentially.
#[derive(Clone, Copy, Debug)]
pub struct WaveGalaxy {
    pub disk_mass: f32,
    pub disk_scale: f32,
    pub spin: f32,
    pub arm_count: u32,
    pub arm_pitch: f32,
    pub arm_phase: f32,
    pub arm_strength: f32,
    pub bar_strength: f32,
    pub bar_length: f32,
    pub bar_phase: f32,
    pub pattern_speed: f32,
}

impl WaveGalaxy {
    pub fn accel(&self, rel: Vec2, time: f32) -> Vec2 {
        let r2 = rel.x * rel.x + rel.y * rel.y;
        if r2 < 1e-8 {
            return Vec2::ZERO;
        }
        let r = r2.sqrt();
        let theta = rel.y.atan2(rel.x);
        let cos_t = rel.x / r;
        let sin_t = rel.y / r;
        let radial = Vec2::new(cos_t, sin_t);
        let tangential = Vec2::new(-sin_t, cos_t);

        let mut a_r = 0.0f32;
        let mut a_t = 0.0f32;

        let m = self.arm_count as f32;
        if self.arm_strength > 0.0 && m > 0.0 {
            let amp = SPIRAL_AMPLITUDE * self.arm_strength * self.disk_mass;
            let s = r / self.disk_scale;
            let e = (-s).exp();
            let envelope = amp * s * s * e;
            let envelope_dr = amp / self.disk_scale * (2.0 * s - s * s) * e;
            let phase = m
                * (theta - self.spin * self.pattern_speed * time
                    + self.spin * self.arm_pitch * s.ln())
                + self.arm_phase;
            let (sin_p, cos_p) = phase.sin_cos();
            let dphase_dr = m * self.spin * self.arm_pitch / r;
            a_r += envelope_dr * cos_p - envelope * sin_p * dphase_dr;
            a_t -= envelope * m * sin_p / r;
        }

        if self.bar_strength > 0.0 && self.bar_length > 0.0 {
            let radius = self.bar_length * self.disk_scale;
            let x = r / radius;
            let denom = 1.0 + x * x;
            let envelope = BAR_AMPLITUDE * self.bar_strength * self.disk_mass * (x * x)
                / (denom * denom * denom);
            let envelope_dr =
                BAR_AMPLITUDE * self.bar_strength * self.disk_mass * 2.0 * x * (1.0 - 2.0 * x * x)
                    / (denom * denom * denom * denom)
                    / radius;
            let phase = 2.0 * (theta - self.spin * self.pattern_speed * time - self.bar_phase);
            let (sin_p, cos_p) = phase.sin_cos();
            a_r += envelope_dr * cos_p;
            a_t -= envelope * 2.0 * sin_p / r;
        }

        radial * a_r + tangential * a_t
    }
}
