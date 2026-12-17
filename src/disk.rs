use crate::sim::{Particle, Species};
use crate::vec::Vec2;
use crate::wave::WaveGalaxy;
use rayon::prelude::*;

const G: f32 = 1.0;

#[derive(Clone, Copy, Debug)]
pub struct DiskGalaxy {
    pub disk_mass: f32,
    pub halo_mass: f32,
    pub disk_scale: f32,
    pub halo_scale: f32,
    pub wave: Option<WaveGalaxy>,
    pub center: Vec2,
    pub velocity: Vec2,
}

impl DiskGalaxy {
    fn total_mass(&self) -> f32 {
        self.disk_mass + self.halo_mass
    }

    /// Acceleration at `rel` relative to this galaxy's center from its
    /// axisymmetric disk plus dark-matter halo. The enclosed mass profile is
    /// the same one used to initialize the circular velocities.
    pub fn base_accel(&self, rel: Vec2, eps: f32) -> Vec2 {
        let r2 = rel.x * rel.x + rel.y * rel.y;
        let r = r2.sqrt();
        if r < 1e-6 {
            return Vec2::ZERO;
        }
        let x = r / self.disk_scale;
        let disk_enclosed = self.disk_mass * (1.0 - (1.0 + x) * (-x).exp());
        let halo_enclosed = self.halo_mass * r2 / (r2 + self.halo_scale * self.halo_scale);
        let soft = r2 + eps * eps;
        let magnitude = G * (disk_enclosed + halo_enclosed) / soft;
        rel * (-magnitude / r)
    }
}

fn species_group(species: Species) -> usize {
    match species {
        Species::StarA | Species::HaloA => 0,
        Species::StarB | Species::HaloB => 1,
    }
}

/// Restricted N-body disk model: collisionless stars orbit differentially in
/// each galaxy's analytic potential and an optional rotating density wave.
/// The two galaxy centers move under their mutual analytic gravity, which
/// captures tidal stripping and tails without discretization noise.
pub struct DiskSystem {
    pub particles: Vec<Particle>,
    pub galaxies: Vec<DiskGalaxy>,
    pub eps: f32,
    pub time: f32,
    acc: Vec<Vec2>,
    center_acc: Vec<Vec2>,
}

impl DiskSystem {
    pub fn new(particles: Vec<Particle>, mut galaxies: Vec<DiskGalaxy>, eps: f32) -> Self {
        let n = galaxies.len().max(1);
        let mut star_mass = vec![0.0f32; n];
        let mut star_pos = vec![Vec2::ZERO; n];
        let mut group_mass = vec![0.0f32; n];
        let mut group_mom = vec![Vec2::ZERO; n];
        for p in &particles {
            let g = species_group(p.species).min(n - 1);
            group_mass[g] += p.mass;
            group_mom[g] += p.vel * p.mass;
            if p.species.is_star() {
                star_mass[g] += p.mass;
                star_pos[g] += p.pos * p.mass;
            }
        }
        for (i, galaxy) in galaxies.iter_mut().enumerate() {
            if star_mass[i] > 0.0 {
                galaxy.center = star_pos[i] * (1.0 / star_mass[i]);
            }
            if group_mass[i] > 0.0 {
                galaxy.velocity = group_mom[i] * (1.0 / group_mass[i]);
            }
        }
        let total_mass: f32 = group_mass.iter().sum();
        let mut particles = particles;
        if total_mass > 0.0 {
            let mut center_offset = Vec2::ZERO;
            let mut velocity_offset = Vec2::ZERO;
            for (i, galaxy) in galaxies.iter().enumerate() {
                center_offset += galaxy.center * group_mass[i];
                velocity_offset += galaxy.velocity * group_mass[i];
            }
            center_offset = center_offset * (1.0 / total_mass);
            velocity_offset = velocity_offset * (1.0 / total_mass);
            for galaxy in &mut galaxies {
                galaxy.center -= center_offset;
                galaxy.velocity -= velocity_offset;
            }
            for p in &mut particles {
                p.pos -= center_offset;
                p.vel -= velocity_offset;
            }
        }
        let mut system = Self {
            acc: vec![Vec2::ZERO; particles.len()],
            center_acc: vec![Vec2::ZERO; galaxies.len()],
            particles,
            galaxies,
            eps,
            time: 0.0,
        };
        system.compute_accels();
        system
    }

    pub fn compute_accels(&mut self) {
        let eps = self.eps;
        if self.galaxies.len() >= 2 {
            let a = self.galaxies[0];
            let b = self.galaxies[1];
            let rel = b.center - a.center;
            let a_rel = a.base_accel(rel, eps) - b.base_accel(-rel, eps);
            let total = a.total_mass() + b.total_mass();
            if total > 0.0 {
                self.center_acc[0] = a_rel * (-b.total_mass() / total);
                self.center_acc[1] = a_rel * (a.total_mass() / total);
            } else {
                self.center_acc[0] = Vec2::ZERO;
                self.center_acc[1] = Vec2::ZERO;
            }
        } else {
            self.center_acc.fill(Vec2::ZERO);
        }

        let galaxies = &self.galaxies;
        let time = self.time;
        let ps = &self.particles;
        self.acc.par_iter_mut().enumerate().for_each(|(i, out)| {
            let p = &ps[i];
            let g = species_group(p.species).min(galaxies.len().saturating_sub(1));
            let own = &galaxies[g];
            let rel = p.pos - own.center;
            let mut a = own.base_accel(rel, eps);
            if galaxies.len() >= 2 {
                let other = &galaxies[1 - g];
                a += other.base_accel(p.pos - other.center, eps);
            }
            if p.species.is_star() {
                if let Some(wave) = own.wave {
                    a += wave.accel(rel, time);
                }
            }
            *out = a;
        });
    }

    pub fn step(&mut self, dt: f32) {
        let half = dt * 0.5;
        for (p, a) in self.particles.iter_mut().zip(self.acc.iter()) {
            p.vel += *a * half;
            p.pos += p.vel * dt;
        }
        for (g, a) in self.galaxies.iter_mut().zip(self.center_acc.iter()) {
            g.velocity += *a * half;
            g.center += g.velocity * dt;
        }
        self.time += dt;
        self.compute_accels();
        for (p, a) in self.particles.iter_mut().zip(self.acc.iter()) {
            p.vel += *a * half;
        }
        for (g, a) in self.galaxies.iter_mut().zip(self.center_acc.iter()) {
            g.velocity += *a * half;
        }
    }

    pub fn advance(&mut self, steps: u32, dt: f32) {
        for _ in 0..steps {
            self.step(dt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::galaxy::{build_system, PresetName};
    use std::f32::consts::TAU;

    fn circular_speed(r: f32) -> f32 {
        let disk_mass = 1.0f32;
        let halo_mass = 4.0f32;
        let disk_scale = 1.2f32;
        let halo_scale = 2.4f32;
        let x = r / disk_scale;
        let disk_enclosed = disk_mass * (1.0 - (1.0 + x) * (-x).exp());
        let halo_enclosed = halo_mass * r * r / (r * r + halo_scale * halo_scale);
        ((disk_enclosed + halo_enclosed) / r).sqrt()
    }

    fn single_galaxy_particles() -> (Vec<Particle>, Vec<DiskGalaxy>) {
        let mut particles = Vec::new();
        for &r in &[2.0f32, 4.0f32] {
            let v = circular_speed(r);
            for k in 0..4 {
                let theta = k as f32 * TAU / 4.0;
                let (s, c) = theta.sin_cos();
                particles.push(Particle {
                    pos: Vec2::new(r * c, r * s),
                    vel: Vec2::new(-s * v, c * v),
                    mass: 1.0,
                    species: Species::StarA,
                    tint: 0.0,
                });
            }
        }
        let galaxies = vec![DiskGalaxy {
            disk_mass: 1.0,
            halo_mass: 4.0,
            disk_scale: 1.2,
            halo_scale: 2.4,
            wave: None,
            center: Vec2::ZERO,
            velocity: Vec2::ZERO,
        }];
        (particles, galaxies)
    }

    #[test]
    fn disk_orbits_rotate_differentially_on_circular_orbits() {
        let (particles, galaxies) = single_galaxy_particles();
        let mut system = DiskSystem::new(particles, galaxies, 0.12);
        let initial = system.particles.clone();
        let dt = 0.01f32;
        system.advance(200, dt);

        let mut angles = [0.0f32; 2];
        for (ring, &radius) in [2.0f32, 4.0f32].iter().enumerate() {
            let mut sum_angle = 0.0f32;
            let mut sum_radius_error = 0.0f32;
            for k in 0..4 {
                let i = ring * 4 + k;
                let p0 = initial[i].pos;
                let p1 = system.particles[i].pos;
                let a0 = p0.y.atan2(p0.x);
                let a1 = p1.y.atan2(p1.x);
                let mut da = a1 - a0;
                while da < -std::f32::consts::PI {
                    da += TAU;
                }
                while da > std::f32::consts::PI {
                    da -= TAU;
                }
                sum_angle += da;
                sum_radius_error += (p1.length() - radius).abs();
            }
            angles[ring] = sum_angle / 4.0;
            let radius_error = sum_radius_error / 4.0;
            assert!(
                radius_error < 0.02,
                "radius {radius} drifted by {radius_error}"
            );
        }
        let expected_inner = circular_speed(2.0) / 2.0 * 2.0;
        let expected_outer = circular_speed(4.0) / 4.0 * 2.0;
        assert!(
            (angles[0] - expected_inner).abs() < expected_inner * 0.03,
            "inner angle {} expected {}",
            angles[0],
            expected_inner
        );
        assert!(
            (angles[1] - expected_outer).abs() < expected_outer * 0.03,
            "outer angle {} expected {}",
            angles[1],
            expected_outer
        );
        assert!(angles[0] > angles[1] * 1.5, "differential rotation");
    }

    fn build_disk_system(preset: PresetName, seed: u64, stars: usize, halos: usize) -> DiskSystem {
        let mut spec = preset.scene_spec(seed);
        spec.stars = stars;
        spec.halos = halos;
        let built = build_system(&spec).unwrap();
        let galaxies = built
            .galaxies
            .into_iter()
            .flatten()
            .map(|g| DiskGalaxy {
                disk_mass: g.disk_mass,
                halo_mass: g.halo_mass,
                disk_scale: g.disk_scale,
                halo_scale: g.halo_scale,
                wave: Some(g.to_wave()),
                center: Vec2::ZERO,
                velocity: Vec2::ZERO,
            })
            .collect();
        DiskSystem::new(built.particles, galaxies, spec.softening)
    }

    fn loose_companion_fraction(system: &DiskSystem) -> f32 {
        let center = system.galaxies[1].center;
        let mut total = 0.0f32;
        let mut loose = 0.0f32;
        for p in &system.particles {
            if p.species == Species::StarB {
                total += p.mass;
                if (p.pos - center).length() > 3.5 {
                    loose += p.mass;
                }
            }
        }
        loose / total.max(1e-6)
    }

    #[test]
    fn satellite_is_tidally_stripped() {
        let mut system = build_disk_system(PresetName::Satellite, 11, 2400, 2400);
        let initial_loose = loose_companion_fraction(&system);
        assert!(initial_loose < 0.05, "initial loose {initial_loose}");
        system.advance(1400, 0.03);
        let final_loose = loose_companion_fraction(&system);
        assert!(
            final_loose > initial_loose + 0.15,
            "satellite was not stripped: {initial_loose} -> {final_loose}"
        );
    }

    #[test]
    fn grand_design_arms_persist_as_a_density_wave() {
        let mut system = build_disk_system(PresetName::GrandDesign, 5, 1200, 1200);
        let wave = system.galaxies[0].wave.unwrap();
        let contrast = |system: &DiskSystem| -> f32 {
            let center = system.galaxies[0].center;
            let mut sum = 0.0f32;
            let mut count = 0u32;
            for p in &system.particles {
                if p.species != Species::StarA {
                    continue;
                }
                let rel = p.pos - center;
                let r = rel.length();
                if !(2.0..=5.0).contains(&r) {
                    continue;
                }
                let theta = rel.y.atan2(rel.x);
                let phase = wave.arm_count as f32
                    * (theta - wave.spin * wave.pattern_speed * system.time
                        + wave.spin * wave.arm_pitch * (r / wave.disk_scale).ln())
                    + wave.arm_phase;
                sum += phase.cos();
                count += 1;
            }
            sum / count.max(1) as f32
        };
        let initial = contrast(&system);
        system.advance(1000, 0.03);
        let later = contrast(&system);
        assert!(initial > 0.15, "initial contrast {initial}");
        assert!(later > 0.15, "arms decayed: {initial} -> {later}");
    }
}
