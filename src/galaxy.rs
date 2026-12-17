use crate::sim::{center_of_mass, total_momentum, Particle, Species};
use crate::vec::Vec2;
use crate::wave::WaveGalaxy;
use anyhow::{bail, Result};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use std::f32::consts::TAU;
use std::str::FromStr;

pub const SIM_DT: f32 = 0.03;
pub const SOFTENING: f32 = 0.12;
pub const THETA: f32 = 0.65;
pub const LIVE_STARS: usize = 6_000;
pub const LIVE_HALO: usize = 8_000;
pub const DEFAULT_FPS: u32 = 24;
pub const DEFAULT_STEPS_PER_FRAME: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PresetName {
    MajorMerger,
    Flyby,
    MinorAccretion,
    HeadOn,
    GrandDesign,
    Spiral,
    BarredSpiral,
    Satellite,
}

impl PresetName {
    pub const ALL: [PresetName; 8] = [
        PresetName::MajorMerger,
        PresetName::Flyby,
        PresetName::MinorAccretion,
        PresetName::HeadOn,
        PresetName::GrandDesign,
        PresetName::Spiral,
        PresetName::BarredSpiral,
        PresetName::Satellite,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::MajorMerger => "major-merger",
            Self::Flyby => "flyby",
            Self::MinorAccretion => "minor-accretion",
            Self::HeadOn => "head-on",
            Self::GrandDesign => "grand-design",
            Self::Spiral => "spiral",
            Self::BarredSpiral => "barred-spiral",
            Self::Satellite => "satellite",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::MajorMerger => "equal-mass spirals falling together into a merger remnant",
            Self::Flyby => "a fast, wide encounter that pulls out long tidal tails",
            Self::MinorAccretion => "a smaller companion is shredded and swallowed",
            Self::HeadOn => "a nearly radial collision that rings and merges",
            Self::GrandDesign => "one isolated grand-design spiral with strong, open arms",
            Self::Spiral => "one isolated, gently wound two-armed spiral",
            Self::BarredSpiral => "one isolated barred spiral with a bright central bar",
            Self::Satellite => {
                "a large spiral tidally stripping a smaller companion in a close orbit"
            }
        }
    }

    /// Presets whose disks carry an imposed rotating density-wave potential so
    /// spiral arms and bars keep their pattern while stars orbit through them.
    pub fn is_rotating(self) -> bool {
        matches!(
            self,
            Self::GrandDesign | Self::Spiral | Self::BarredSpiral | Self::Satellite
        )
    }

    pub fn scene_spec(self, seed: u64) -> SceneSpec {
        let mut spec = SceneSpec {
            preset: self,
            seed,
            stars: LIVE_STARS,
            halos: LIVE_HALO,
            dt: SIM_DT,
            steps_per_frame: DEFAULT_STEPS_PER_FRAME,
            theta: THETA,
            softening: SOFTENING,
            disk_mass: 1.0,
            halo_mass: 4.0,
            mass_ratio: 1.0,
            disk_scale: 1.2,
            halo_scale: 2.4,
            separation: 15.0,
            impact: 1.0,
            v_radial: 0.30,
            v_tangent: 0.35,
            spin_a: 1.0,
            spin_b: 1.0,
            arm_count: 2,
            arm_strength: 0.85,
            arm_pitch: 2.3,
            bar_strength: 0.0,
            bar_length: 0.0,
            companion_scale: 1.0,
            pattern_speed: 0.25,
            view_half_height: 13.0,
        };

        match self {
            Self::MajorMerger => {}
            Self::Flyby => {
                spec.mass_ratio = 0.7;
                spec.separation = 16.0;
                spec.impact = 4.0;
                spec.v_radial = 0.55;
                spec.v_tangent = 1.15;
                spec.spin_b = -1.0;
                spec.steps_per_frame = 1;
                spec.view_half_height = 16.0;
            }
            Self::MinorAccretion => {
                spec.mass_ratio = 0.35;
                spec.separation = 15.0;
                spec.impact = 2.0;
                spec.v_radial = 0.28;
                spec.v_tangent = 0.40;
                spec.spin_b = -1.0;
                spec.view_half_height = 13.0;
            }
            Self::HeadOn => {
                spec.separation = 14.0;
                spec.impact = 0.1;
                spec.v_radial = 0.32;
                spec.v_tangent = 0.05;
                spec.spin_b = -1.0;
                spec.view_half_height = 13.0;
            }
            Self::GrandDesign => {
                spec.mass_ratio = 0.0;
                spec.steps_per_frame = 1;
                spec.arm_strength = 0.95;
                spec.arm_pitch = 2.0;
                spec.pattern_speed = 0.20;
                spec.view_half_height = 9.0;
            }
            Self::Spiral => {
                spec.mass_ratio = 0.0;
                spec.steps_per_frame = 1;
                spec.arm_strength = 0.65;
                spec.arm_pitch = 3.0;
                spec.pattern_speed = 0.18;
                spec.view_half_height = 9.0;
            }
            Self::BarredSpiral => {
                spec.mass_ratio = 0.0;
                spec.steps_per_frame = 1;
                spec.arm_strength = 0.65;
                spec.arm_pitch = 2.5;
                spec.bar_strength = 0.90;
                spec.bar_length = 2.1;
                spec.pattern_speed = 0.20;
                spec.view_half_height = 9.0;
            }
            Self::Satellite => {
                spec.mass_ratio = 0.10;
                spec.companion_scale = 0.55;
                spec.steps_per_frame = 1;
                spec.separation = 7.5;
                spec.impact = 0.0;
                spec.v_radial = 0.0;
                spec.v_tangent = 0.824;
                spec.spin_b = -1.0;
                spec.arm_strength = 0.85;
                spec.arm_pitch = 2.3;
                spec.pattern_speed = 0.20;
                spec.view_half_height = 10.5;
            }
        }

        spec
    }
}

impl FromStr for PresetName {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_ascii_lowercase().replace('_', "-").as_str() {
            "major-merger" | "major" | "merger" | "spiral-collision" => Ok(Self::MajorMerger),
            "flyby" | "fly-by" => Ok(Self::Flyby),
            "minor-accretion" | "minor" | "accretion" => Ok(Self::MinorAccretion),
            "head-on" | "headon" => Ok(Self::HeadOn),
            "grand-design" | "granddesign" => Ok(Self::GrandDesign),
            "spiral" | "regular-spiral" | "spiral-rotating" => Ok(Self::Spiral),
            "barred-spiral" | "barred" | "bar" => Ok(Self::BarredSpiral),
            "satellite" | "spiral-satellite" | "with-satellite" => Ok(Self::Satellite),
            other => Err(format!(
                "unknown preset '{other}' (choose major-merger, flyby, minor-accretion, head-on, grand-design, spiral, barred-spiral, satellite)"
            )),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SceneSpec {
    pub preset: PresetName,
    pub seed: u64,
    pub stars: usize,
    pub halos: usize,
    pub dt: f32,
    pub steps_per_frame: u32,
    pub theta: f32,
    pub softening: f32,
    pub disk_mass: f32,
    pub halo_mass: f32,
    /// Mass of galaxy B divided by mass of galaxy A. Zero means a single galaxy.
    pub mass_ratio: f32,
    pub disk_scale: f32,
    pub halo_scale: f32,
    /// Size multiplier for galaxy B's disk and halo.
    pub companion_scale: f32,
    pub separation: f32,
    pub impact: f32,
    pub v_radial: f32,
    pub v_tangent: f32,
    pub spin_a: f32,
    pub spin_b: f32,
    /// Number of logarithmic spiral arms.
    pub arm_count: u32,
    /// Relative amplitude of the spiral perturbation in the initial disk.
    pub arm_strength: f32,
    /// Cotangent of the spiral pitch angle: larger values wind the arms more tightly.
    pub arm_pitch: f32,
    /// Relative amplitude of the central bar perturbation.
    pub bar_strength: f32,
    /// Bar half-length in units of the disk scale length.
    pub bar_length: f32,
    /// Angular pattern speed of the density wave in radians per simulation time unit
    /// (density-wave presets only).
    pub pattern_speed: f32,
    pub view_half_height: f32,
}

fn preset_salt(preset: PresetName) -> u64 {
    match preset {
        PresetName::MajorMerger => 0x9E37_79B9_7F4A_7C15,
        PresetName::Flyby => 0xD1B5_4A32_D192_ED03,
        PresetName::MinorAccretion => 0x94D0_49BB_1331_11EB,
        PresetName::HeadOn => 0xBF58_476D_1CE4_E5B9,
        PresetName::GrandDesign => 0x2545_F491_4F6C_DD1D,
        PresetName::Spiral => 0x9FB2_1C65_1A4B_8E1D,
        PresetName::BarredSpiral => 0xC2B2_AE3D_27D4_EB4F,
        PresetName::Satellite => 0x1656_67B1_9E37_79F9,
    }
}

fn normal(rng: &mut impl Rng) -> f32 {
    let u1 = rng.gen::<f32>().max(1e-7);
    let u2 = rng.gen::<f32>();
    (-2.0 * u1.ln()).sqrt() * (TAU * u2).cos()
}

fn circular_speed(r: f32, disk_mass: f32, halo_mass: f32, disk_scale: f32, halo_scale: f32) -> f32 {
    let x = r / disk_scale;
    let disk_enclosed = disk_mass * (1.0 - (1.0 + x) * (-x).exp());
    let halo_enclosed = halo_mass * (r * r) / (r * r + halo_scale * halo_scale);
    ((disk_enclosed + halo_enclosed) / r.max(1e-4))
        .max(0.0)
        .sqrt()
}

struct GalaxyBuild {
    disk_mass: f32,
    halo_mass: f32,
    disk_scale: f32,
    halo_scale: f32,
    spin: f32,
    center: Vec2,
    bulk: Vec2,
    n_stars: usize,
    n_halos: usize,
    star_species: Species,
    halo_species: Species,
    arm_count: u32,
    arm_strength: f32,
    arm_pitch: f32,
    arm_phase: f32,
    bar_strength: f32,
    bar_radius: f32,
    bar_phase: f32,
}

fn add_galaxy(rng: &mut ChaCha8Rng, out: &mut Vec<Particle>, g: &GalaxyBuild) {
    let star_mass = g.disk_mass / g.n_stars as f32;
    let star_cut = 5.0 * g.disk_scale;
    for _ in 0..g.n_stars {
        let (r, theta) = loop {
            // An exponential disk has radial density r * exp(-r/Rd), so the
            // radius is drawn as the sum of two exponentials (a Gamma(2) draw).
            let u1 = rng.gen::<f32>().clamp(1e-7, 1.0 - 1e-7);
            let u2 = rng.gen::<f32>().clamp(1e-7, 1.0 - 1e-7);
            let r = -g.disk_scale * (u1 * u2).ln();
            if !(0.03..=star_cut).contains(&r) {
                continue;
            }
            let theta = rng.gen::<f32>() * TAU;
            let phase = g.arm_count as f32
                * (theta + g.spin * g.arm_pitch * (r / g.disk_scale).ln())
                + g.arm_phase;
            let mut weight = 1.0 + g.arm_strength * phase.cos();
            if g.bar_radius > 0.0 && r < g.bar_radius {
                let x = r / g.bar_radius;
                let window = (1.0 - x * x).max(0.0);
                weight += g.bar_strength * window * window * (2.0 * (theta - g.bar_phase)).cos();
            }
            if rng.gen::<f32>() * (1.0 + g.arm_strength + g.bar_strength) <= weight {
                break (r, theta);
            }
        };
        let (sin_t, cos_t) = theta.sin_cos();
        let radial = Vec2::new(cos_t, sin_t);
        let tangential = Vec2::new(-sin_t, cos_t);
        let v_c = circular_speed(r, g.disk_mass, g.halo_mass, g.disk_scale, g.halo_scale);
        let sigma = 0.035 * v_c;
        let v_tan = v_c * 0.97 * g.spin + normal(rng) * sigma;
        let v_rad = normal(rng) * sigma;
        let base = g.star_species.origin();
        let core = (-(r / (1.6 * g.disk_scale)).powi(2)).exp();
        let tint = base + (0.5 - base) * core;

        out.push(Particle {
            pos: g.center + radial * r,
            vel: g.bulk + tangential * v_tan + radial * v_rad,
            mass: star_mass,
            species: g.star_species,
            tint,
        });
    }

    let halo_mass = g.halo_mass / g.n_halos as f32;
    let halo_cut = 8.0 * g.halo_scale;
    for _ in 0..g.n_halos {
        let (r, theta) = loop {
            let u = rng.gen::<f32>().clamp(1e-7, 1.0 - 1e-7);
            let r = g.halo_scale * (u / (1.0 - u)).sqrt();
            if (0.03..=halo_cut).contains(&r) {
                break (r, rng.gen::<f32>() * TAU);
            }
        };
        let (sin_t, cos_t) = theta.sin_cos();
        let radial = Vec2::new(cos_t, sin_t);
        let tangential = Vec2::new(-sin_t, cos_t);
        let v_c = circular_speed(r, g.disk_mass, g.halo_mass, g.disk_scale, g.halo_scale);
        let sigma = 0.38 * v_c;
        let v_tan = 0.30 * v_c * g.spin;
        let dispersion = Vec2::new(normal(rng) * sigma, normal(rng) * sigma);

        out.push(Particle {
            pos: g.center + radial * r,
            vel: g.bulk + tangential * v_tan + dispersion,
            mass: halo_mass,
            species: g.halo_species,
            tint: g.halo_species.origin(),
        });
    }
}

fn rotate(v: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

/// Per-galaxy initial parameters needed to build the density-wave potential.
pub struct GalaxyWaveBuild {
    pub disk_mass: f32,
    pub halo_mass: f32,
    pub disk_scale: f32,
    pub halo_scale: f32,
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

impl GalaxyWaveBuild {
    pub fn to_wave(&self) -> WaveGalaxy {
        WaveGalaxy {
            disk_mass: self.disk_mass,
            disk_scale: self.disk_scale,
            spin: self.spin,
            arm_count: self.arm_count,
            arm_pitch: self.arm_pitch,
            arm_phase: self.arm_phase,
            arm_strength: self.arm_strength,
            bar_strength: self.bar_strength,
            bar_length: self.bar_length,
            bar_phase: self.bar_phase,
            pattern_speed: self.pattern_speed,
        }
    }
}

pub struct BuiltSystem {
    pub particles: Vec<Particle>,
    pub galaxies: Vec<Option<GalaxyWaveBuild>>,
}

pub fn build_particles(spec: &SceneSpec) -> Result<Vec<Particle>> {
    Ok(build_system(spec)?.particles)
}

pub fn build_system(spec: &SceneSpec) -> Result<BuiltSystem> {
    let stars = spec.stars;
    let halos = spec.halos;
    if stars < 2 {
        bail!("need at least 2 star particles");
    }
    if halos < 2 {
        bail!("need at least 2 halo particles");
    }
    if spec.mass_ratio < 0.0 || !spec.mass_ratio.is_finite() {
        bail!("mass ratio must be zero (single galaxy) or positive and finite");
    }
    if spec.companion_scale <= 0.0 || !spec.companion_scale.is_finite() {
        bail!("companion scale must be positive and finite");
    }
    if spec.arm_count == 0 {
        bail!("arm count must be at least 1");
    }

    let mut rng = ChaCha8Rng::seed_from_u64(spec.seed ^ preset_salt(spec.preset));
    let q = spec.mass_ratio;
    let has_companion = q > 0.0;
    let mass_a = spec.disk_mass + spec.halo_mass;
    let mass_b = mass_a * q;
    let mass_total = mass_a + mass_b;
    let frac_a = mass_a / mass_total;

    let stars_a = if has_companion {
        ((stars as f32 * frac_a).round() as usize).clamp(1, stars - 1)
    } else {
        stars
    };
    let halos_a = if has_companion {
        ((halos as f32 * frac_a).round() as usize).clamp(1, halos - 1)
    } else {
        halos
    };

    let r_rel = Vec2::new(spec.separation, spec.impact);
    let v_rel = Vec2::new(-spec.v_radial, -spec.v_tangent);
    let (center_a, center_b, bulk_a, bulk_b) = if has_companion {
        (
            r_rel * -0.5,
            r_rel * 0.5,
            v_rel * (-(mass_b / mass_total)),
            v_rel * (mass_a / mass_total),
        )
    } else {
        (Vec2::ZERO, Vec2::ZERO, Vec2::ZERO, Vec2::ZERO)
    };
    let arm_phase_a = rng.gen::<f32>() * TAU;
    let arm_phase_b = rng.gen::<f32>() * TAU;
    let bar_phase_a = rng.gen::<f32>() * std::f32::consts::PI;
    let bar_phase_b = rng.gen::<f32>() * std::f32::consts::PI;
    let companion_scale = if has_companion {
        spec.companion_scale
    } else {
        1.0
    };

    let mut particles = Vec::with_capacity(stars + halos);
    let mut galaxies = Vec::with_capacity(2);

    add_galaxy(
        &mut rng,
        &mut particles,
        &GalaxyBuild {
            disk_mass: spec.disk_mass,
            halo_mass: spec.halo_mass,
            disk_scale: spec.disk_scale,
            halo_scale: spec.halo_scale,
            spin: spec.spin_a,
            center: center_a,
            bulk: bulk_a,
            n_stars: stars_a,
            n_halos: halos_a,
            star_species: Species::StarA,
            halo_species: Species::HaloA,
            arm_count: spec.arm_count,
            arm_strength: spec.arm_strength,
            arm_pitch: spec.arm_pitch,
            arm_phase: arm_phase_a,
            bar_strength: spec.bar_strength,
            bar_radius: spec.bar_length * spec.disk_scale,
            bar_phase: bar_phase_a,
        },
    );
    galaxies.push(Some(GalaxyWaveBuild {
        disk_mass: spec.disk_mass,
        halo_mass: spec.halo_mass,
        disk_scale: spec.disk_scale,
        halo_scale: spec.halo_scale,
        spin: spec.spin_a,
        arm_count: spec.arm_count,
        arm_pitch: spec.arm_pitch,
        arm_phase: arm_phase_a,
        arm_strength: spec.arm_strength,
        bar_strength: spec.bar_strength,
        bar_length: spec.bar_length,
        bar_phase: bar_phase_a,
        pattern_speed: spec.pattern_speed,
    }));

    if has_companion {
        let disk_scale_b = spec.disk_scale * companion_scale;
        let halo_scale_b = spec.halo_scale * companion_scale;
        add_galaxy(
            &mut rng,
            &mut particles,
            &GalaxyBuild {
                disk_mass: spec.disk_mass * q,
                halo_mass: spec.halo_mass * q,
                disk_scale: disk_scale_b,
                halo_scale: halo_scale_b,
                spin: spec.spin_b,
                center: center_b,
                bulk: bulk_b,
                n_stars: stars - stars_a,
                n_halos: halos - halos_a,
                star_species: Species::StarB,
                halo_species: Species::HaloB,
                arm_count: spec.arm_count,
                arm_strength: spec.arm_strength,
                arm_pitch: spec.arm_pitch,
                arm_phase: arm_phase_b,
                bar_strength: spec.bar_strength,
                bar_radius: spec.bar_length * disk_scale_b,
                bar_phase: bar_phase_b,
            },
        );
        galaxies.push(Some(GalaxyWaveBuild {
            disk_mass: spec.disk_mass * q,
            halo_mass: spec.halo_mass * q,
            disk_scale: disk_scale_b,
            halo_scale: halo_scale_b,
            spin: spec.spin_b,
            arm_count: spec.arm_count,
            arm_pitch: spec.arm_pitch,
            arm_phase: arm_phase_b,
            arm_strength: spec.arm_strength,
            bar_strength: spec.bar_strength,
            bar_length: spec.bar_length,
            bar_phase: bar_phase_b,
            pattern_speed: spec.pattern_speed,
        }));
    } else {
        galaxies.push(None);
    }

    let (com, total_mass) = center_of_mass(&particles);
    let com_vel = total_momentum(&particles) * (1.0 / total_mass);
    for p in &mut particles {
        p.pos -= com;
        p.vel -= com_vel;
    }

    let angle = rng.gen::<f32>() * TAU;
    for p in &mut particles {
        p.pos = rotate(p.pos, angle);
        p.vel = rotate(p.vel, angle);
    }
    for galaxy in galaxies.iter_mut().flatten() {
        galaxy.arm_phase -= galaxy.arm_count as f32 * angle;
        galaxy.bar_phase += angle;
    }

    Ok(BuiltSystem {
        particles,
        galaxies,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::NBody;

    #[test]
    fn presets_build_with_balanced_initial_conditions() {
        for preset in PresetName::ALL {
            let mut spec = preset.scene_spec(42);
            spec.stars = 400;
            spec.halos = 600;
            let ps = build_particles(&spec).unwrap();
            assert_eq!(ps.len(), 1000);
            assert_eq!(ps.iter().filter(|p| p.species.is_star()).count(), 400);

            let (com, _) = center_of_mass(&ps);
            assert!(com.length() < 1e-3, "{} com {com:?}", preset.name());
            let momentum = total_momentum(&ps);
            assert!(
                momentum.length() < 1e-2,
                "{} momentum {momentum:?}",
                preset.name()
            );
            let energy = crate::sim::kinetic_energy(&ps)
                + crate::sim::potential_energy_direct(&ps, spec.softening);
            assert!(energy.is_finite());
        }
    }

    #[test]
    fn scales_linearly_with_particle_counts() {
        let spec = PresetName::MajorMerger.scene_spec(7);
        let ps = build_particles(&spec).unwrap();
        assert_eq!(ps.len(), spec.stars + spec.halos);
    }

    #[test]
    fn simulation_runs_for_a_few_steps() {
        let mut spec = PresetName::MajorMerger.scene_spec(7);
        spec.stars = 100;
        spec.halos = 150;
        let ps = build_particles(&spec).unwrap();
        let mut body = NBody::new(ps, spec.softening, spec.theta);
        body.advance(5, spec.dt);
        assert!(body
            .particles
            .iter()
            .all(|p| p.pos.x.is_finite() && p.pos.y.is_finite()));
    }

    #[test]
    fn preset_aliases_parse() {
        assert_eq!(
            "spiral-collision".parse::<PresetName>().unwrap(),
            PresetName::MajorMerger
        );
        assert_eq!("fly-by".parse::<PresetName>().unwrap(), PresetName::Flyby);
        assert!("nonsense".parse::<PresetName>().is_err());
    }
}
