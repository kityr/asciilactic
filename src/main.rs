use anyhow::{Context, Result};
use asciilactic::app::{self, AppOptions, VisualSettings};
use asciilactic::codec::ClipWriter;
use asciilactic::field::Dims;
use asciilactic::galaxy::{PresetName, DEFAULT_FPS};
use asciilactic::glyph::{ColorArg, GlyphArg, Theme};
use asciilactic::source::{collect_clips, LiveScene, LiveSource, PlaylistSource};
use clap::{Args, Parser, Subcommand};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

#[derive(Parser, Debug)]
#[command(
    name = "asciilactic",
    version,
    about = "A terminal galaxy-collision screensaver",
    long_about = "Watch two galaxies collide in a full-screen terminal display. \
Run the simulation live, record high-fidelity clips offline, or play clips back without re-running the physics."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run a galaxy simulation live in the terminal
    Live(LiveArgs),
    /// Simulate and write a .glx clip for later playback
    Record(RecordArgs),
    /// Play one or more recorded clips
    Play(PlayArgs),
    /// Run full-screen as a rotating screensaver (any key exits unless --ignore-input)
    Screensaver(ScreensaverArgs),
}

#[derive(Args, Debug, Clone)]
struct VisualArgs {
    /// Glyph style: auto, braille, quadrant, blocks, bars, ascii, custom:...
    #[arg(long, default_value = "auto", value_name = "STYLE")]
    glyphs: GlyphArg,

    /// Color theme: aurora, phosphor, amber, ice, mono
    #[arg(long, default_value = "aurora", value_name = "THEME")]
    theme: Theme,

    /// Color depth: auto, truecolor, 256, 16, mono
    #[arg(long, default_value = "auto", value_name = "MODE")]
    color: ColorArg,

    /// Terminal cell height divided by width
    #[arg(
        long,
        default_value_t = 2.0,
        value_parser = parse_cell_aspect,
        value_name = "RATIO"
    )]
    cell_aspect: f32,
}

impl Default for VisualArgs {
    fn default() -> Self {
        Self {
            glyphs: GlyphArg::Auto,
            theme: Theme::Aurora,
            color: ColorArg::Auto,
            cell_aspect: 2.0,
        }
    }
}

impl VisualArgs {
    fn settings(&self) -> VisualSettings {
        VisualSettings {
            glyphs: self.glyphs.resolve(),
            theme: self.theme,
            color: self.color.resolve(),
            cell_aspect: self.cell_aspect,
        }
    }
}

#[derive(Args, Debug, Clone)]
struct LiveArgs {
    /// Scene preset: major-merger, flyby, minor-accretion, head-on, grand-design, spiral, barred-spiral, satellite
    #[arg(long, default_value = "major-merger", value_name = "NAME")]
    preset: PresetName,

    /// Random seed for the galaxy initial conditions
    #[arg(long, default_value_t = 42)]
    seed: u64,

    /// Total star particles (default: 6000 for every preset)
    #[arg(long, value_parser = parse_particle_count, value_name = "N")]
    stars: Option<u32>,

    /// Total dark-matter particles (default: 8000 for every preset)
    #[arg(long, value_parser = parse_particle_count, value_name = "N")]
    halo: Option<u32>,

    /// Display frames per second
    #[arg(long, default_value_t = DEFAULT_FPS, value_parser = parse_fps)]
    fps: u32,

    /// Simulation field resolution
    #[arg(long, default_value = "256x144", value_name = "WxH")]
    field: Dims,

    /// Simulation steps per displayed frame
    #[arg(long, value_parser = parse_steps, value_name = "N")]
    steps_per_frame: Option<u32>,

    #[command(flatten)]
    visual: VisualArgs,
}

impl Default for LiveArgs {
    fn default() -> Self {
        Self {
            preset: PresetName::MajorMerger,
            seed: 42,
            stars: None,
            halo: None,
            fps: DEFAULT_FPS,
            field: Dims::DEFAULT,
            steps_per_frame: None,
            visual: VisualArgs::default(),
        }
    }
}

#[derive(Args, Debug, Clone)]
struct RecordArgs {
    /// Scene preset: major-merger, flyby, minor-accretion, head-on, grand-design, spiral, barred-spiral, satellite
    #[arg(long, default_value = "major-merger", value_name = "NAME")]
    preset: PresetName,

    /// Random seed for the galaxy initial conditions
    #[arg(long, default_value_t = 42)]
    seed: u64,

    /// Clip length in seconds
    #[arg(long, default_value_t = 30, value_parser = parse_seconds)]
    seconds: u32,

    /// Playback frame rate stored in the clip
    #[arg(long, default_value_t = DEFAULT_FPS, value_parser = parse_fps)]
    fps: u32,

    /// Slow-motion factor: divides the physics timestep, slowing motion and improving time resolution
    #[arg(long, default_value_t = 1.0, value_parser = parse_slow_factor, value_name = "FACTOR")]
    slow: f32,

    /// End early when estimated visible Braille dots fall below N (0 disables)
    #[arg(long, default_value_t = 12, value_parser = parse_stop_dots, value_name = "DOTS")]
    stop_dots: u32,

    /// Simulation field resolution
    #[arg(long, default_value = "256x144", value_name = "WxH")]
    field: Dims,

    /// Simulation steps per recorded frame
    #[arg(long, value_parser = parse_steps, value_name = "N")]
    steps_per_frame: Option<u32>,

    /// Total star particles (default: 18000)
    #[arg(long, value_parser = parse_particle_count, value_name = "N")]
    stars: Option<u32>,

    /// Total dark-matter particles (default: 16000)
    #[arg(long, value_parser = parse_particle_count, value_name = "N")]
    halo: Option<u32>,

    /// Output clip path
    #[arg(short = 'o', long = "output", value_name = "FILE")]
    output: PathBuf,
}

#[derive(Args, Debug, Clone)]
struct PlaylistArgs {
    /// .glx clip files to play (order is preserved unless --shuffle is set)
    #[arg(value_name = "CLIP")]
    files: Vec<PathBuf>,

    /// Add every .glx clip found in this directory (repeatable)
    #[arg(long = "dir", value_name = "DIR")]
    dirs: Vec<PathBuf>,

    /// Also recurse into subdirectories of --dir
    #[arg(short = 'r', long)]
    recursive: bool,

    /// Shuffle the playlist and reshuffle after each full pass
    #[arg(long)]
    shuffle: bool,

    /// Seed for shuffle order (and live screensaver scenes when no clips are given)
    #[arg(long, value_name = "SEED")]
    seed: Option<u64>,
}

#[derive(Args, Debug, Clone)]
struct PlayArgs {
    #[command(flatten)]
    playlist: PlaylistArgs,

    /// Stop after the last clip instead of looping
    #[arg(long)]
    no_loop: bool,

    /// Ignore all keyboard and mouse input; run until killed or the window closes
    #[arg(long)]
    ignore_input: bool,

    #[command(flatten)]
    visual: VisualArgs,
}

#[derive(Args, Debug, Clone)]
struct ScreensaverArgs {
    #[command(flatten)]
    playlist: PlaylistArgs,

    /// Seconds per live scene before rotating when no clips or dirs are given
    #[arg(long, default_value_t = 30, value_parser = parse_scene_seconds)]
    scene_seconds: u32,

    /// Ignore all keyboard and mouse input; run until killed or the window closes
    #[arg(long)]
    ignore_input: bool,

    #[command(flatten)]
    visual: VisualArgs,
}

fn parse_fps(s: &str) -> std::result::Result<u32, String> {
    let v: u32 = s.parse().map_err(|_| format!("invalid fps '{s}'"))?;
    if (1..=60).contains(&v) {
        Ok(v)
    } else {
        Err("fps must be between 1 and 60".to_string())
    }
}

fn parse_steps(s: &str) -> std::result::Result<u32, String> {
    let v: u32 = s.parse().map_err(|_| format!("invalid step count '{s}'"))?;
    if (1..=10).contains(&v) {
        Ok(v)
    } else {
        Err("steps per frame must be between 1 and 10".to_string())
    }
}

fn parse_slow_factor(s: &str) -> std::result::Result<f32, String> {
    let v: f32 = s
        .parse()
        .map_err(|_| format!("invalid slow-motion factor '{s}'"))?;
    if v.is_finite() && (1.0..=16.0).contains(&v) {
        Ok(v)
    } else {
        Err("slow-motion factor must be between 1.0 and 16.0".to_string())
    }
}

fn parse_stop_dots(s: &str) -> std::result::Result<u32, String> {
    let v: u32 = s
        .parse()
        .map_err(|_| format!("invalid stop-dots value '{s}'"))?;
    if v <= 1_000_000 {
        Ok(v)
    } else {
        Err("stop-dots must be between 0 and 1000000".to_string())
    }
}

fn parse_seconds(s: &str) -> std::result::Result<u32, String> {
    let v: u32 = s
        .parse()
        .map_err(|_| format!("invalid seconds value '{s}'"))?;
    if (1..=600).contains(&v) {
        Ok(v)
    } else {
        Err("seconds must be between 1 and 600".to_string())
    }
}

fn parse_scene_seconds(s: &str) -> std::result::Result<u32, String> {
    let v: u32 = s
        .parse()
        .map_err(|_| format!("invalid seconds value '{s}'"))?;
    if (5..=3600).contains(&v) {
        Ok(v)
    } else {
        Err("scene seconds must be between 5 and 3600".to_string())
    }
}

fn parse_particle_count(s: &str) -> std::result::Result<u32, String> {
    let v: u32 = s
        .parse()
        .map_err(|_| format!("invalid particle count '{s}'"))?;
    if (20..=200_000).contains(&v) {
        Ok(v)
    } else {
        Err("particle count must be between 20 and 200000".to_string())
    }
}

fn parse_cell_aspect(s: &str) -> std::result::Result<f32, String> {
    let v: f32 = s
        .parse()
        .map_err(|_| format!("invalid cell aspect '{s}'"))?;
    if v.is_finite() && (1.0..=4.0).contains(&v) {
        Ok(v)
    } else {
        Err("cell aspect must be between 1.0 and 4.0".to_string())
    }
}

fn run_live(args: &LiveArgs) -> Result<()> {
    let mut settings = args.visual.settings();
    let mut presets = vec![args.preset];
    for preset in PresetName::ALL {
        if preset != args.preset {
            presets.push(preset);
        }
    }
    let mut source = LiveSource::new(
        presets,
        args.seed,
        args.stars,
        args.halo,
        args.steps_per_frame,
        args.field,
        args.fps,
        None,
    )?;
    app::run(&mut source, &mut settings, AppOptions::default())
}

fn run_record(args: &RecordArgs) -> Result<()> {
    let mut spec = args.preset.scene_spec(args.seed);
    let default_stars = (spec.stars as u32).saturating_mul(3);
    let default_halo = (spec.halos as u32).saturating_mul(2);
    spec.stars = args.stars.unwrap_or(default_stars) as usize;
    spec.halos = args.halo.unwrap_or(default_halo) as usize;
    if let Some(steps) = args.steps_per_frame {
        spec.steps_per_frame = steps;
    }
    spec.dt /= args.slow;
    let total_frames = args
        .seconds
        .checked_mul(args.fps)
        .context("clip length is too large")?;

    let title = format!(
        "{} | seed {} | {} stars + {} halo | {}x{}",
        args.preset.name(),
        args.seed,
        spec.stars,
        spec.halos,
        args.field.width,
        args.field.height
    );
    eprintln!(
        "recording '{}': {}s at {} fps = {} frames, slow x{}, {} stars + {} halo, field {}",
        args.output.display(),
        args.seconds,
        args.fps,
        total_frames,
        args.slow,
        spec.stars,
        spec.halos,
        args.field
    );
    if args.stop_dots > 0 {
        eprintln!(
            "  ending early if estimated visible Braille dots fall below {}",
            args.stop_dots
        );
    }

    let started = Instant::now();
    let rotating = spec.preset.is_rotating();
    let mut scene = LiveScene::new(spec, args.field)?;
    let mut writer = ClipWriter::create(&args.output, args.field, args.fps, total_frames, &title)?;
    let progress_every = (total_frames / 10).max(1);
    let mut written = 0u32;
    let mut stopped_early = false;

    for index in 0..total_frames {
        let frame = scene.next_frame();
        let dots = frame.dot_estimate();
        if !rotating && args.stop_dots > 0 && written >= args.fps && dots < args.stop_dots as f32 {
            stopped_early = true;
            eprintln!(
                "\r  fading out at frame {} ({:.1} estimated dots); ending clip early",
                index + 1,
                dots
            );
            break;
        }
        writer
            .write_frame(&frame)
            .with_context(|| format!("failed while writing frame {written}"))?;
        written += 1;
        if written.is_multiple_of(progress_every) || written == total_frames {
            eprint!(
                "\r  frame {}/{} ({}%)",
                written,
                total_frames,
                written * 100 / total_frames
            );
            let _ = std::io::stderr().flush();
        }
    }
    writer.finish()?;
    eprintln!(
        "\nfinished in {:.1}s -> {} ({} frames, {:.1}s{})",
        started.elapsed().as_secs_f32(),
        args.output.display(),
        written,
        written as f32 / args.fps as f32,
        if stopped_early { ", stopped early" } else { "" }
    );
    Ok(())
}

fn run_play(args: &PlayArgs) -> Result<()> {
    let mut settings = args.visual.settings();
    let paths = collect_clips(
        &args.playlist.files,
        &args.playlist.dirs,
        args.playlist.recursive,
    )?;
    let mut source = PlaylistSource::new(
        paths,
        !args.no_loop,
        args.playlist.shuffle,
        args.playlist.seed,
    )?;
    let options = AppOptions {
        exit_on_any_key: false,
        ignore_input: args.ignore_input,
    };
    app::run(&mut source, &mut settings, options)
}

fn run_screensaver(args: &ScreensaverArgs) -> Result<()> {
    let mut settings = args.visual.settings();
    let options = AppOptions {
        exit_on_any_key: true,
        ignore_input: args.ignore_input,
    };
    let has_playlist_input = !args.playlist.files.is_empty() || !args.playlist.dirs.is_empty();
    if has_playlist_input {
        let paths = collect_clips(
            &args.playlist.files,
            &args.playlist.dirs,
            args.playlist.recursive,
        )?;
        let mut source =
            PlaylistSource::new(paths, true, args.playlist.shuffle, args.playlist.seed)?;
        app::run(&mut source, &mut settings, options)
    } else {
        let mut source = LiveSource::new(
            PresetName::ALL.to_vec(),
            args.playlist.seed.unwrap_or(42),
            None,
            None,
            None,
            Dims::DEFAULT,
            DEFAULT_FPS,
            Some(args.scene_seconds as f32),
        )?;
        app::run(&mut source, &mut settings, options)
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        None => run_live(&LiveArgs::default()),
        Some(Commands::Live(args)) => run_live(&args),
        Some(Commands::Record(args)) => run_record(&args),
        Some(Commands::Play(args)) => run_play(&args),
        Some(Commands::Screensaver(args)) => run_screensaver(&args),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("asciilactic: {error:#}");
            ExitCode::FAILURE
        }
    }
}
