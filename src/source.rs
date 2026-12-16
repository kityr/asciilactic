use crate::codec::ClipReader;
use crate::field::{Dims, DisplayField, Projector};
use crate::galaxy::{build_particles, PresetName, SceneSpec};
use crate::sim::NBody;
use crate::vec::Vec2;
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

pub trait FrameSource {
    fn next_frame(&mut self) -> Result<Option<DisplayField>>;
    fn fps(&self) -> u32;
    fn next_scene(&mut self) -> Result<()> {
        Ok(())
    }
    fn status(&self) -> String;
}

pub struct LiveScene {
    pub preset: PresetName,
    pub spec: SceneSpec,
    pub body: NBody,
    projector: Projector,
    frames_emitted: u64,
    pub title: String,
}

impl LiveScene {
    pub fn new(spec: SceneSpec, dims: Dims) -> Result<Self> {
        let particles = build_particles(&spec)?;
        let title = format!(
            "{} | seed {} | {} particles",
            spec.preset.name(),
            spec.seed,
            particles.len()
        );
        let body = NBody::new(particles, spec.softening, spec.theta);
        let mut projector = Projector::new(dims, Vec2::ZERO, spec.view_half_height);
        projector.calibrate(&body.particles);
        Ok(Self {
            preset: spec.preset,
            spec,
            body,
            projector,
            frames_emitted: 0,
            title,
        })
    }

    pub fn next_frame(&mut self) -> DisplayField {
        self.body.advance(self.spec.steps_per_frame, self.spec.dt);
        self.frames_emitted += 1;
        self.projector.render(&self.body.particles)
    }

    pub fn frames_emitted(&self) -> u64 {
        self.frames_emitted
    }

    pub fn particle_count(&self) -> usize {
        self.body.particles.len()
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

pub struct PlaylistSource {
    paths: Vec<PathBuf>,
    index: usize,
    current: ClipReader,
    looping: bool,
}

impl PlaylistSource {
    pub fn new(paths: Vec<PathBuf>, looping: bool) -> Result<Self> {
        if paths.is_empty() {
            bail!("no clip files were given");
        }
        let current = ClipReader::open(&paths[0])?;
        Ok(Self {
            paths,
            index: 0,
            current,
            looping,
        })
    }

    fn load_index(&mut self, index: usize) -> Result<()> {
        let reader = ClipReader::open(&self.paths[index])?;
        self.current = reader;
        self.index = index;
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
}
