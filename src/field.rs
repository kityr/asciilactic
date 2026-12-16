use crate::sim::Particle;
use crate::vec::Vec2;
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dims {
    pub width: usize,
    pub height: usize,
}

impl Dims {
    pub const DEFAULT: Dims = Dims {
        width: 256,
        height: 144,
    };
}

impl Default for Dims {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl fmt::Display for Dims {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

impl FromStr for Dims {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        let lower = s.to_ascii_lowercase();
        let (w, h) = lower
            .split_once('x')
            .ok_or_else(|| "field size must look like 256x144".to_string())?;
        let width: usize = w
            .parse()
            .map_err(|_| format!("invalid field width in '{s}'"))?;
        let height: usize = h
            .parse()
            .map_err(|_| format!("invalid field height in '{s}'"))?;
        if width < 32 || height < 32 || width > 1024 || height > 1024 {
            return Err("field dimensions must each be between 32 and 1024".to_string());
        }
        if width.saturating_mul(height) > 1_000_000 {
            return Err("field has too many cells (limit is 1,000,000)".to_string());
        }
        Ok(Self { width, height })
    }
}

#[derive(Clone, Debug)]
pub struct DisplayField {
    pub width: usize,
    pub height: usize,
    pub density: Vec<u16>,
    pub tint: Vec<u8>,
}

impl DisplayField {
    pub fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            density: Vec::new(),
            tint: Vec::new(),
        }
    }

    pub fn cell_count(&self) -> usize {
        self.width.saturating_mul(self.height)
    }

    pub fn is_valid(&self) -> bool {
        let n = self.cell_count();
        self.width > 0 && self.height > 0 && self.density.len() == n && self.tint.len() == n
    }

    /// Expected number of lit Braille dots on a 120x40-cell terminal.
    ///
    /// The renderer lights a sub-cell with probability roughly equal to its
    /// displayed density, so mean density times the reference dot grid gives a
    /// stable measure of how much is still visible on screen.
    pub fn dot_estimate(&self) -> f32 {
        if !self.is_valid() {
            return 0.0;
        }
        let sum: f64 = self.density.iter().map(|d| *d as f64 / 65535.0).sum();
        (sum / self.cell_count() as f64) as f32 * 32_640.0
    }
}

const TONE_K: f32 = 64.0;

pub struct Projector {
    pub dims: Dims,
    pub center: Vec2,
    pub view_half_height: f32,
    exposure_ref: f32,
}

impl Projector {
    pub fn new(dims: Dims, center: Vec2, view_half_height: f32) -> Self {
        Self {
            dims,
            center,
            view_half_height,
            exposure_ref: 1.0,
        }
    }

    pub fn exposure_ref(&self) -> f32 {
        self.exposure_ref
    }

    pub fn calibrate(&mut self, particles: &[Particle]) {
        let (raw, _) = self.splat(particles);
        let mut positive: Vec<f32> = raw.into_iter().filter(|v| *v > 0.0).collect();
        if positive.is_empty() {
            self.exposure_ref = 1.0;
            return;
        }
        positive.sort_by(|a, b| a.total_cmp(b));
        let index = ((positive.len() - 1) as f32 * 0.99).round() as usize;
        self.exposure_ref = positive[index].max(1e-6);
    }

    pub fn render(&self, particles: &[Particle]) -> DisplayField {
        let (raw, tint_sum) = self.splat(particles);
        let n = raw.len();
        let inv_ref = 1.0 / self.exposure_ref.max(1e-6);
        let denom = (1.0 + TONE_K).ln();
        let mut density = Vec::with_capacity(n);
        let mut tint = Vec::with_capacity(n);

        for (d, t) in raw.iter().zip(tint_sum.iter()) {
            let value = if *d > 0.0 {
                ((1.0 + TONE_K * *d * inv_ref).ln() / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            density.push((value * 65535.0).round() as u16);
            let mix = if *d > 0.0 {
                (*t / *d).clamp(0.0, 1.0)
            } else {
                0.5
            };
            tint.push((mix * 255.0).round() as u8);
        }

        DisplayField {
            width: self.dims.width,
            height: self.dims.height,
            density,
            tint,
        }
    }

    fn splat(&self, particles: &[Particle]) -> (Vec<f32>, Vec<f32>) {
        let width = self.dims.width;
        let height = self.dims.height;
        let n = width * height;
        let mut raw = vec![0.0f32; n];
        let mut tint = vec![0.0f32; n];

        let fw = width as f32;
        let fh = height as f32;
        let view_h = self.view_half_height * 2.0;
        let view_w = view_h * fw / fh;

        for p in particles {
            if !p.species.is_star() {
                continue;
            }
            let u = (p.pos.x - self.center.x) / view_w + 0.5;
            let v = 0.5 - (p.pos.y - self.center.y) / view_h;
            let px = u * fw - 0.5;
            let py = v * fh - 0.5;
            let x0 = px.floor() as i32;
            let y0 = py.floor() as i32;
            let fx = px - x0 as f32;
            let fy = py - y0 as f32;
            let mass = p.mass;
            let origin = p.tint;

            let mut add = |xi: i32, yi: i32, weight: f32| {
                if weight <= 0.0 || xi < 0 || yi < 0 {
                    return;
                }
                let xi = xi as usize;
                let yi = yi as usize;
                if xi >= width || yi >= height {
                    return;
                }
                let idx = yi * width + xi;
                let m = mass * weight;
                raw[idx] += m;
                tint[idx] += m * origin;
            };

            add(x0, y0, (1.0 - fx) * (1.0 - fy));
            add(x0 + 1, y0, fx * (1.0 - fy));
            add(x0, y0 + 1, (1.0 - fx) * fy);
            add(x0 + 1, y0 + 1, fx * fy);
        }

        (raw, tint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Species;

    fn particle(x: f32, y: f32, mass: f32, species: Species) -> Particle {
        Particle {
            pos: Vec2::new(x, y),
            vel: Vec2::ZERO,
            mass,
            species,
            tint: species.origin(),
        }
    }

    #[test]
    fn dims_parse_and_validate() {
        assert_eq!(
            "256x144".parse::<Dims>().unwrap(),
            Dims {
                width: 256,
                height: 144
            }
        );
        assert_eq!(
            "320X180".parse::<Dims>().unwrap(),
            Dims {
                width: 320,
                height: 180
            }
        );
        assert!("12x12".parse::<Dims>().is_err());
        assert!("3000x100".parse::<Dims>().is_err());
        assert!("nope".parse::<Dims>().is_err());
        assert_eq!(Dims::default().to_string(), "256x144");
    }

    #[test]
    fn projection_keeps_stars_in_view_and_drops_others() {
        let dims = Dims {
            width: 64,
            height: 36,
        };
        let mut projector = Projector::new(dims, Vec2::ZERO, 10.0);
        let inside = vec![
            particle(0.0, 0.0, 1.0, Species::StarA),
            particle(2.0, -1.0, 1.0, Species::StarB),
        ];
        projector.calibrate(&inside);
        assert!(projector.exposure_ref() > 0.0);

        let field = projector.render(&inside);
        assert!(field.is_valid());
        assert!(field.density.iter().any(|d| *d > 0));
        assert!(field.density[0..10].iter().all(|d| *d == 0));

        let far = vec![particle(1_000.0, 1_000.0, 1.0, Species::StarA)];
        let empty = projector.render(&far);
        assert!(empty.density.iter().all(|d| *d == 0));
        assert!(empty.tint.iter().all(|t| *t == 128));
    }

    #[test]
    fn dot_estimate_scales_with_mean_display_density() {
        let black = DisplayField {
            width: 64,
            height: 36,
            density: vec![0; 64 * 36],
            tint: vec![128; 64 * 36],
        };
        assert_eq!(black.dot_estimate(), 0.0);

        let half = DisplayField {
            width: 64,
            height: 36,
            density: vec![u16::MAX / 2; 64 * 36],
            tint: vec![128; 64 * 36],
        };
        let estimate = half.dot_estimate();
        assert!((estimate - 16_320.0).abs() < 50.0, "estimate {estimate}");

        let fine = DisplayField {
            width: 128,
            height: 72,
            density: vec![u16::MAX / 2; 128 * 72],
            tint: vec![128; 128 * 72],
        };
        assert!((fine.dot_estimate() - estimate).abs() < 1.0);
    }

    #[test]
    fn tint_tracks_galaxy_population() {
        let dims = Dims {
            width: 64,
            height: 36,
        };
        let mut projector = Projector::new(dims, Vec2::ZERO, 10.0);
        let a = vec![particle(0.0, 0.0, 1.0, Species::StarA)];
        let b = vec![particle(0.0, 0.0, 1.0, Species::StarB)];
        projector.calibrate(&a);

        let field_a = projector.render(&a);
        let field_b = projector.render(&b);
        let max_a = field_a.density.iter().copied().max().unwrap();
        let max_b = field_b.density.iter().copied().max().unwrap();
        assert!(max_a > 0 && max_b > 0);

        let ia = field_a
            .density
            .iter()
            .enumerate()
            .max_by_key(|(_, d)| **d)
            .unwrap()
            .0;
        let ib = field_b
            .density
            .iter()
            .enumerate()
            .max_by_key(|(_, d)| **d)
            .unwrap()
            .0;
        assert!(field_a.tint[ia] < 20);
        assert!(field_b.tint[ib] > 235);
    }
}
