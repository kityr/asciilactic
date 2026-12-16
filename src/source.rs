use crate::codec::ClipReader;
use crate::field::{Dims, DisplayField, Projector};
use crate::galaxy::{build_particles, PresetName, SceneSpec};
use crate::sim::{NBody, Particle, Species};
use crate::vec::Vec2;
use anyhow::{bail, Context, Result};
use rand::seq::SliceRandom;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::fs;
use std::path::{Path, PathBuf};

/// Estimated Braille dots below which a scene counts as faded out.
pub const DEFAULT_FADE_DOTS: f32 = 12.0;

pub trait FrameSource {
    fn next_frame(&mut self) -> Result<Option<DisplayField>>;
    fn fps(&self) -> u32;
    fn next_scene(&mut self) -> Result<()> {
        Ok(())
    }
    fn status(&self) -> String;
}

fn group_index(species: Species) -> usize {
    match species {
        Species::StarA | Species::HaloA => 0,
        Species::StarB | Species::HaloB => 1,
    }
}

fn group_center(particles: &[Particle], group: usize) -> Vec2 {
    let mut mass = 0.0f32;
    let mut moment = Vec2::ZERO;
    for p in particles {
        if group_index(p.species) == group {
            mass += p.mass;
            moment += p.pos * p.mass;
        }
    }
    if mass > 0.0 {
        moment * (1.0 / mass)
    } else {
        Vec2::ZERO
    }
}

fn rotate(v: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

struct KinematicScene {
    base: Vec<Particle>,
    current: Vec<Particle>,
    centers: [Vec2; 2],
    spins: [f32; 2],
    orbit_omega: f32,
    pattern_speed: f32,
    time: f32,
}

impl KinematicScene {
    fn new(spec: &SceneSpec, particles: Vec<Particle>) -> Self {
        let centers = [group_center(&particles, 0), group_center(&particles, 1)];
        let orbit_omega = if spec.mass_ratio > 0.0 && spec.separation > 0.0 {
            let r = Vec2::new(spec.separation, spec.impact);
            let v = Vec2::new(-spec.v_radial, -spec.v_tangent);
            (r.x * v.y - r.y * v.x) / (r.x * r.x + r.y * r.y)
        } else {
            0.0
        };
        Self {
            current: particles.clone(),
            base: particles,
            centers,
            spins: [spec.spin_a, spec.spin_b],
            orbit_omega,
            pattern_speed: spec.pattern_speed,
            time: 0.0,
        }
    }

    fn advance(&mut self, dt: f32) {
        self.time += dt;
        let orbit_angle = self.orbit_omega * self.time;
        let angles = [
            self.spins[0] * self.pattern_speed * self.time,
            self.spins[1] * self.pattern_speed * self.time,
        ];
        for (base, current) in self.base.iter().zip(self.current.iter_mut()) {
            let group = group_index(base.species);
            let local = rotate(base.pos - self.centers[group], angles[group]);
            let center = rotate(self.centers[group], orbit_angle);
            current.pos = center + local;
        }
    }
}

enum SceneBackend {
    NBody(NBody),
    Kinematic(KinematicScene),
}

pub struct LiveScene {
    pub preset: PresetName,
    pub spec: SceneSpec,
    backend: SceneBackend,
    projector: Projector,
    frames_emitted: u64,
    pub title: String,
}

impl LiveScene {
    pub fn new(spec: SceneSpec, dims: Dims) -> Result<Self> {
        let particles = build_particles(&spec)?;
        let rotating = spec.preset.is_rotating();
        let title = format!(
            "{} | seed {} | {} particles{}",
            spec.preset.name(),
            spec.seed,
            particles.len(),
            if rotating { " | rotating" } else { "" }
        );
        let mut projector = Projector::new(dims, Vec2::ZERO, spec.view_half_height);
        let backend = if rotating {
            let scene = KinematicScene::new(&spec, particles);
            projector.calibrate(&scene.current);
            SceneBackend::Kinematic(scene)
        } else {
            let body = NBody::new(particles, spec.softening, spec.theta);
            projector.calibrate(&body.particles);
            SceneBackend::NBody(body)
        };
        Ok(Self {
            preset: spec.preset,
            spec,
            backend,
            projector,
            frames_emitted: 0,
            title,
        })
    }

    pub fn next_frame(&mut self) -> DisplayField {
        let Self {
            backend,
            projector,
            spec,
            frames_emitted,
            ..
        } = self;
        let frame = match backend {
            SceneBackend::NBody(body) => {
                body.advance(spec.steps_per_frame, spec.dt);
                projector.render(&body.particles)
            }
            SceneBackend::Kinematic(scene) => {
                scene.advance(spec.dt * spec.steps_per_frame as f32);
                projector.render(&scene.current)
            }
        };
        *frames_emitted += 1;
        frame
    }

    pub fn frames_emitted(&self) -> u64 {
        self.frames_emitted
    }

    pub fn particle_count(&self) -> usize {
        match &self.backend {
            SceneBackend::NBody(body) => body.particles.len(),
            SceneBackend::Kinematic(scene) => scene.current.len(),
        }
    }
}

fn make_live_scene(
    preset: PresetName,
    seed: u64,
    stars_override: Option<u32>,
    halos_override: Option<u32>,
    steps_override: Option<u32>,
    dims: Dims,
) -> Result<LiveScene> {
    let mut spec = preset.scene_spec(seed);
    if let Some(n) = stars_override {
        spec.stars = n as usize;
    }
    if let Some(n) = halos_override {
        spec.halos = n as usize;
    }
    if let Some(n) = steps_override {
        spec.steps_per_frame = n;
    }
    LiveScene::new(spec, dims)
}

pub struct LiveSource {
    presets: Vec<PresetName>,
    preset_index: usize,
    seed: u64,
    stars_override: Option<u32>,
    halos_override: Option<u32>,
    steps_override: Option<u32>,
    dims: Dims,
    fps: u32,
    scene_frames: Option<u64>,
    frames_in_scene: u64,
    fade_dots: f32,
    scene: LiveScene,
}

impl LiveSource {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        presets: Vec<PresetName>,
        seed: u64,
        stars_override: Option<u32>,
        halos_override: Option<u32>,
        steps_override: Option<u32>,
        dims: Dims,
        fps: u32,
        scene_seconds: Option<f32>,
    ) -> Result<Self> {
        if presets.is_empty() {
            bail!("a live source needs at least one preset");
        }
        let scene_frames =
            scene_seconds.map(|seconds| ((seconds.max(0.1) * fps as f32).round() as u64).max(1));
        let scene = make_live_scene(
            presets[0],
            seed,
            stars_override,
            halos_override,
            steps_override,
            dims,
        )?;
        Ok(Self {
            presets,
            preset_index: 0,
            seed,
            stars_override,
            halos_override,
            steps_override,
            dims,
            fps,
            scene_frames,
            frames_in_scene: 0,
            fade_dots: DEFAULT_FADE_DOTS,
            scene,
        })
    }

    fn advance_scene(&mut self) -> Result<()> {
        if self.presets.len() > 1 {
            self.preset_index = (self.preset_index + 1) % self.presets.len();
        }
        self.seed = self.seed.wrapping_add(1);
        self.scene = make_live_scene(
            self.presets[self.preset_index],
            self.seed,
            self.stars_override,
            self.halos_override,
            self.steps_override,
            self.dims,
        )?;
        self.frames_in_scene = 0;
        Ok(())
    }
}

impl FrameSource for LiveSource {
    fn next_frame(&mut self) -> Result<Option<DisplayField>> {
        if let Some(limit) = self.scene_frames {
            if self.frames_in_scene >= limit {
                self.advance_scene()?;
            }
        }
        let frame = self.scene.next_frame();
        self.frames_in_scene += 1;

        // Once a scene has mostly left the view, rotate to the next preset
        // instead of leaving a nearly empty starfield on screen.
        let warmup = (self.fps as u64).max(1);
        if !self.scene.preset.is_rotating()
            && self.scene.frames_emitted() >= warmup
            && frame.dot_estimate() < self.fade_dots
        {
            self.advance_scene()?;
            let next = self.scene.next_frame();
            self.frames_in_scene = 1;
            return Ok(Some(next));
        }

        Ok(Some(frame))
    }

    fn fps(&self) -> u32 {
        self.fps
    }

    fn next_scene(&mut self) -> Result<()> {
        self.advance_scene()
    }

    fn status(&self) -> String {
        self.scene.title.clone()
    }
}

fn is_glx(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("glx"))
}

fn collect_dir(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = fs::read_dir(dir)
        .with_context(|| format!("failed to read directory '{}'", dir.display()))?;
    for entry in entries {
        let entry =
            entry.with_context(|| format!("failed to read an entry in '{}'", dir.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .with_context(|| format!("failed to inspect '{}'", path.display()))?;
        if file_type.is_dir() {
            if recursive {
                collect_dir(&path, true, out)?;
            }
        } else if (file_type.is_file() || (file_type.is_symlink() && path.is_file()))
            && is_glx(&path)
        {
            out.push(path);
        }
    }
    Ok(())
}

/// Expands explicit clip paths plus all `.glx` files found in `dirs`.
pub fn collect_clips(files: &[PathBuf], dirs: &[PathBuf], recursive: bool) -> Result<Vec<PathBuf>> {
    let mut clips = files.to_vec();
    if !dirs.is_empty() {
        let mut from_dirs = Vec::new();
        for dir in dirs {
            collect_dir(dir, recursive, &mut from_dirs)?;
        }
        from_dirs.sort();
        from_dirs.dedup();
        clips.extend(from_dirs);
    }
    if clips.is_empty() {
        if dirs.is_empty() {
            bail!("no clips were given (pass .glx files or --dir DIR)");
        }
        bail!("no .glx clips found in the given --dir directories");
    }
    Ok(clips)
}

fn shuffle_paths(paths: &mut [PathBuf], rng: &mut ChaCha8Rng, avoid_first: Option<&Path>) {
    paths.shuffle(rng);
    if paths.len() > 1 {
        if let Some(avoid) = avoid_first {
            if paths[0] == avoid {
                paths.swap(0, 1);
            }
        }
    }
}

pub struct PlaylistSource {
    paths: Vec<PathBuf>,
    index: usize,
    current: ClipReader,
    looping: bool,
    shuffle: Option<ChaCha8Rng>,
    last_played: Option<PathBuf>,
}

impl PlaylistSource {
    pub fn new(
        paths: Vec<PathBuf>,
        looping: bool,
        shuffle: bool,
        shuffle_seed: Option<u64>,
    ) -> Result<Self> {
        if paths.is_empty() {
            bail!("no clip files were given");
        }
        let mut paths = paths;
        let mut rng = shuffle
            .then(|| ChaCha8Rng::seed_from_u64(shuffle_seed.unwrap_or_else(rand::random::<u64>)));
        if let Some(rng) = rng.as_mut() {
            shuffle_paths(&mut paths, rng, None);
        }
        let current = ClipReader::open(&paths[0])?;
        Ok(Self {
            paths,
            index: 0,
            current,
            looping,
            shuffle: rng,
            last_played: None,
        })
    }

    fn load_index(&mut self, index: usize) -> Result<()> {
        let reader = ClipReader::open(&self.paths[index])?;
        self.current = reader;
        self.index = index;
        self.last_played = Some(self.paths[index].clone());
        Ok(())
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

impl FrameSource for PlaylistSource {
    fn next_frame(&mut self) -> Result<Option<DisplayField>> {
        loop {
            if let Some(frame) = self.current.next_frame()? {
                return Ok(Some(frame));
            }
            if self.index + 1 < self.paths.len() {
                let next = self.index + 1;
                self.load_index(next)?;
                continue;
            }
            if self.looping {
                if let Some(rng) = self.shuffle.as_mut() {
                    let last = self.last_played.clone();
                    shuffle_paths(&mut self.paths, rng, last.as_deref());
                }
                self.load_index(0)?;
                continue;
            }
            return Ok(None);
        }
    }

    fn fps(&self) -> u32 {
        self.current.meta().fps
    }

    fn next_scene(&mut self) -> Result<()> {
        let next = (self.index + 1) % self.paths.len();
        self.load_index(next)
    }

    fn status(&self) -> String {
        let meta = self.current.meta();
        let label = file_label(&self.paths[self.index]);
        let title = if meta.title.is_empty() {
            label
        } else {
            format!("{} | {}", meta.title, label)
        };
        format!(
            "{} | {:.0}s | clip {}/{}",
            title,
            meta.duration_seconds(),
            self.index + 1,
            self.paths.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::ClipWriter;
    use std::fs;

    fn write_one_frame_clip(path: &Path) {
        let dims = Dims {
            width: 32,
            height: 32,
        };
        let mut writer = ClipWriter::create(path, dims, 24, 1, "").unwrap();
        let field = DisplayField {
            width: 32,
            height: 32,
            density: vec![0; 32 * 32],
            tint: vec![128; 32 * 32],
        };
        writer.write_frame(&field).unwrap();
        writer.finish().unwrap();
    }

    fn relative_names(root: &Path, paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|p| {
                p.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn live_source_produces_frames_and_changes_them() {
        let mut source = LiveSource::new(
            vec![PresetName::MajorMerger],
            1,
            Some(80),
            Some(120),
            Some(1),
            Dims {
                width: 64,
                height: 36,
            },
            24,
            None,
        )
        .unwrap();
        assert_eq!(source.fps(), 24);
        let a = source.next_frame().unwrap().unwrap();
        let b = source.next_frame().unwrap().unwrap();
        assert_eq!(a.width, 64);
        assert_eq!(a.height, 36);
        assert!(a.is_valid() && b.is_valid());
        assert_ne!(a.density, b.density);
        assert!(source.status().contains("major-merger"));
    }

    #[test]
    fn rotating_preset_moves_without_running_gravity() {
        let mut spec = PresetName::GrandDesign.scene_spec(3);
        spec.stars = 500;
        spec.halos = 700;
        let mut scene = LiveScene::new(
            spec,
            Dims {
                width: 96,
                height: 54,
            },
        )
        .unwrap();
        let a = scene.next_frame();
        let b = scene.next_frame();
        assert!(scene.title.contains("rotating"));
        assert_ne!(a.density, b.density);
        assert!(a.dot_estimate() > DEFAULT_FADE_DOTS);
        assert_eq!(scene.particle_count(), 1200);
    }

    #[test]
    fn live_source_rotates_scene_when_it_fades() {
        let mut source = LiveSource::new(
            vec![PresetName::MajorMerger, PresetName::Flyby],
            1,
            Some(80),
            Some(120),
            Some(1),
            Dims {
                width: 64,
                height: 36,
            },
            1,
            None,
        )
        .unwrap();
        source.fade_dots = f32::INFINITY;
        assert!(source.status().contains("major-merger"));
        let _ = source.next_frame().unwrap().unwrap();
        assert!(source.status().contains("flyby"));
    }

    #[test]
    fn live_source_can_cycle_scenes() {
        let mut source = LiveSource::new(
            vec![PresetName::MajorMerger, PresetName::Flyby],
            1,
            Some(60),
            Some(90),
            Some(1),
            Dims {
                width: 48,
                height: 27,
            },
            24,
            Some(0.1),
        )
        .unwrap();
        let first = source.next_frame().unwrap().unwrap();
        for _ in 0..3 {
            let _ = source.next_frame().unwrap().unwrap();
        }
        assert!(source.status().contains("flyby"));
        assert_eq!(first.density.len(), 48 * 27);
    }

    #[test]
    fn collect_clips_scans_directories_and_filters_glx() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("sub")).unwrap();
        for name in ["a.glx", "b.glx", "z.glx", "sub/c.glx"] {
            fs::write(root.join(name), b"placeholder").unwrap();
        }
        for name in ["note.txt", "sub/note.txt"] {
            fs::write(root.join(name), b"ignore me").unwrap();
        }

        let root_arg = vec![root.to_path_buf()];
        let direct = collect_clips(&[], &root_arg, false).unwrap();
        assert_eq!(relative_names(root, &direct), ["a.glx", "b.glx", "z.glx"]);

        let recursive = collect_clips(&[], &root_arg, true).unwrap();
        assert_eq!(
            relative_names(root, &recursive),
            ["a.glx", "b.glx", "sub/c.glx", "z.glx"]
        );

        assert!(collect_clips(&[], &[], false).is_err());
        assert!(collect_clips(&[], &[root.join("missing")], false).is_err());
    }

    #[test]
    fn collect_clips_preserves_explicit_file_order_and_skips_empty_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("empty")).unwrap();
        fs::write(root.join("a.glx"), b"placeholder").unwrap();
        fs::write(root.join("b.glx"), b"placeholder").unwrap();

        let explicit = vec![root.join("b.glx"), root.join("a.glx")];
        let clips = collect_clips(&explicit, &[], false).unwrap();
        assert_eq!(clips, explicit);

        assert!(collect_clips(&[], &[root.join("empty")], false).is_err());
    }

    #[test]
    fn shuffled_playlist_covers_every_clip_and_reshuffles_without_repeats() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["a.glx", "b.glx", "c.glx"] {
            write_one_frame_clip(&root.join(name));
        }
        let files = collect_clips(&[], &[root.to_path_buf()], false).unwrap();
        let mut source = PlaylistSource::new(files, true, true, Some(1234)).unwrap();

        let mut labels = Vec::new();
        for _ in 0..12 {
            let frame = source.next_frame().unwrap().unwrap();
            assert_eq!((frame.width, frame.height), (32, 32));
            labels.push(source.status().split(" | ").next().unwrap().to_string());
        }

        for pass in labels.chunks(3) {
            let mut sorted = pass.to_vec();
            sorted.sort();
            assert_eq!(sorted, ["a.glx", "b.glx", "c.glx"]);
        }
        for boundary in [3usize, 6, 9] {
            assert_ne!(labels[boundary - 1], labels[boundary]);
        }
    }

    #[test]
    fn shuffled_playlist_is_deterministic_for_a_fixed_seed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["a.glx", "b.glx", "c.glx"] {
            write_one_frame_clip(&root.join(name));
        }
        let files = collect_clips(&[], &[root.to_path_buf()], false).unwrap();

        let mut first = PlaylistSource::new(files.clone(), true, true, Some(99)).unwrap();
        let mut second = PlaylistSource::new(files, true, true, Some(99)).unwrap();
        for _ in 0..6 {
            let _ = first.next_frame().unwrap();
            let _ = second.next_frame().unwrap();
            assert_eq!(first.status(), second.status());
        }
    }
}
