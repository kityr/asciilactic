# asciilactic

A full-screen terminal screensaver for galaxies: watch two galaxies collide, evolve, and merge, or watch grand-design, regular, barred, and satellite spirals rotate. Drawn with Braille dots, block characters, or ASCII, it can run live or play back a clip that was simulated and recorded earlier.

![asciilactic major merger animation](assets/major-merger.gif)

*Major merger playback of `major-merger-90s.glx`: recorded with `--slow 3` and sped up 3× here to show the evolution at normal speed.*

```text
asciilactic live
```

## Features

- 2D self-gravitating N-body simulation: stars plus dark-matter halos, Barnes–Hut gravity, softened forces, and a kick-drift-kick leapfrog integrator.
- Eight seeded presets: four collisions/encounters plus grand-design, regular, barred, and satellite spiral galaxies.
- Automatic fade-out handling: live scenes rotate out and recordings can end early instead of lingering on an empty starfield.
- Recording controls for slow motion (`--slow`) and longer, smoother evolution.
- Live mode and prerecorded `.glx` clips share the same renderer.
- Glyph styles: Braille dots, quadrant blocks, shade blocks, vertical bars, ASCII, and custom symbol ramps.
- Themes and color-depth fallbacks, including monochrome and `NO_COLOR`.
- Resize-aware full-screen display with keyboard controls.
- Directory playlists, recursive scanning, and a reshuffling shuffle mode.
- `screensaver` mode that loops scenes and exits on any key, plus `--ignore-input` for unattended playback.

## Build and run

```sh
cargo build --release
./target/release/asciilactic
```

With no subcommand, the app starts a live major merger. Use `cargo run --release -- ...` if you do not want to invoke the binary directly.

## Commands

```text
asciilactic [live] [OPTIONS]
asciilactic record [OPTIONS] -o CLIP.glx
asciilactic play [OPTIONS] [CLIP]...
asciilactic screensaver [OPTIONS] [CLIP]...
```

`play` and `screensaver` also accept `--dir DIR` instead of explicit files.

### Live

```sh
asciilactic live --preset flyby --seed 7
asciilactic live --preset barred-spiral --glyphs braille
asciilactic live --preset major-merger --stars 4000 --halo 6000
asciilactic live --glyphs braille --theme aurora --color truecolor --fps 30
```

Useful live options:

| Option | Meaning |
|---|---|
| `--preset NAME` | `major-merger`, `flyby`, `minor-accretion`, `head-on`, `grand-design`, `spiral`, `barred-spiral`, `satellite` |
| `--seed N` | Initial-condition seed |
| `--stars N` | Total star particles (default 6,000 for every preset) |
| `--halo N` | Total dark-matter particles (default 8,000) |
| `--fps N` | Display and simulation frame rate, 1–60 (default 24) |
| `--steps-per-frame N` | Simulation steps per displayed frame, 1–10 |
| `--field WxH` | Simulation field resolution (default `256x144`) |
| `--cell-aspect R` | Terminal cell height/width ratio (default 2.0) |

If a machine cannot compute a new frame within the frame interval, simulated time simply advances more slowly. There is no catch-up loop and no dropped physics steps.

When a live collision scene has mostly left the view, it automatically rotates to the next preset instead of sitting on an almost empty field. The cutoff is about 12 estimated visible Braille dots after at least one second of the scene.

### Presets

| Preset | Behavior |
|---|---|
| `major-merger` | Equal-mass spirals falling together into a merger remnant (N-body) |
| `flyby` | Fast, wide encounter pulling out long tidal tails (N-body) |
| `minor-accretion` | A smaller companion is shredded and swallowed (N-body) |
| `head-on` | A nearly radial collision that rings and merges (N-body) |
| `grand-design` | One isolated galaxy with strong, open two-armed spirals |
| `spiral` | One isolated, gently wound two-armed spiral |
| `barred-spiral` | One isolated spiral with a bright central bar |
| `satellite` | A large spiral with a small companion in a wide orbit |

The four rotating presets use the same generated galaxy distributions but advance them as a rigid pattern rotation (with the satellite orbiting its primary) rather than N-body gravity. This keeps grand-design arms and bars crisp indefinitely; the collision presets use full self-gravitating evolution.

### Record

Recording runs the same simulation offline, with more particles by default, and writes frames to a clip:

```sh
asciilactic record --preset major-merger --seed 42 --seconds 30 -o merger.glx
asciilactic record --preset flyby --seconds 20 --stars 12000 --halo 14000 -o flyby.glx

# Slower, smoother, longer-feeling evolution
asciilactic record --preset major-merger --seconds 90 --fps 30 --slow 3 -o merger90.glx
asciilactic record --preset barred-spiral --seconds 60 --slow 2 -o barred.glx
```

Defaults: 30 seconds at 24 fps, `256x144` field, 18,000 star particles and 16,000 dark-matter particles (3× and 2× the live counts), `--slow 1`, and `--stop-dots 12`. Override with `--stars`, `--halo`, `--steps-per-frame`, `--field`, `--fps`, `--slow`, and `--stop-dots`.

- `--slow FACTOR` (1.0–16.0) divides the physics timestep while leaving the output frame rate alone. A larger value means slower motion and finer time resolution; for rotating presets it slows the pattern rotation and satellite orbit. Combine it with a longer `--seconds` to prolong the interesting part of a scene.
- `--stop-dots N` ends a recording early once the estimated number of visible Braille dots on a 120×40-cell terminal drops below `N`, after at least one second has been recorded. The default `12` stops before the screen is effectively empty and trims dead space from long flybys or out-of-frame scenes. Set it to `0` to always record the full requested length. Rotating presets never fade and are not auto-stopped.
- When a clip ends early, its header records the actual frame count and duration.

A clip stores the display-density fields, not a terminal recording. Playback can therefore change glyph style, theme, color depth, and terminal size without re-simulating anything.

### Play

```sh
asciilactic play merger.glx
asciilactic play merger.glx flyby.glx --glyphs ascii --theme amber --no-loop
asciilactic play --dir ~/clips --shuffle
asciilactic play --dir ~/clips --shuffle --recursive --seed 7
```

- Clips loop by default; `--no-loop` stops after the last clip.
- Press `n` to skip to the next file.
- `--dir DIR` adds every `.glx` file found directly in `DIR`. The flag is repeatable and ignores other file types.
- `-r` / `--recursive` also scans subdirectories of each `--dir`.
- Explicit clip paths keep their order; directory clips are sorted before being appended.
- `--shuffle` shuffles the whole playlist and reshuffles after every full pass, avoiding an immediate repeat of the clip that just finished. Use `--seed N` for a repeatable order.
- `--ignore-input` ignores all keyboard and mouse input. The playlist keeps running until the process receives a signal or the terminal window closes.

### Screensaver

```sh
asciilactic screensaver
asciilactic screensaver merger.glx flyby.glx --glyphs braille
asciilactic screensaver --dir ~/clips --shuffle
```

- With no clips and no `--dir`, live presets rotate automatically every 30 seconds (change with `--scene-seconds`).
- With clips and/or `--dir`, the clip playlist loops just like `play`.
- Normally the first key press exits. Mouse clicks are never captured; they do not by themselves exit.
- `--ignore-input` disables the key-press exit and all playback controls, so keys and mouse input are ignored completely.

When `--ignore-input` is active, terminal `Ctrl+C` is treated as an ordinary key event and ignored. Stop the process with `kill <pid>`, a window-close signal, or terminate the launcher.

For a terminal used as a non-interactive wallpaper:

```sh
asciilactic play --dir ~/clips --shuffle --ignore-input
```

`asciilactic` does not try to detect idle time outside its own terminal. Use a shell, tmux, or terminal-emulator launcher to start `asciilactic screensaver` after an idle period.

## Controls

Screensaver mode (without `--ignore-input`): any key exits. In live, play, and the default command; all controls are disabled under `--ignore-input`:

| Key | Action |
|---|---|
| `q`, `Esc`, `Ctrl+C` | Quit |
| `Space` | Pause / resume |
| `g` | Cycle glyph style: Braille → quadrant → blocks → bars → ASCII |
| `t` | Cycle theme: aurora → phosphor → amber → ice → mono |
| `n` | Next scene / next clip |
| `?` or `h` | Toggle the help overlay |

## Glyph styles

```text
--glyphs auto                 # Braille on UTF-8 terminals, ASCII fallback
--glyphs braille              # 2×4 dots per cell
--glyphs quadrant             # filled 2×2 sub-cell blocks
--glyphs blocks               # ░ ▒ ▓ █ shade ramp
--glyphs bars                 # ▁ ▂ ▃ ▄ ▅ ▆ ▇ █ vertical ramp
--glyphs ascii                # ' .:-=+*#%@'
--glyphs 'custom:·•●'         # ordered brightness tiers
```

Braille and quadrant styles use ordered dithering from the density field, so sparse outer stars become individual dots or partial blocks and dense cores fill in. Cell-based styles pick a ramp character from the local density.

Custom ramps must contain at least two single-width, printable characters; at least one must be visible. If the ramp starts with a space, that space is treated as the empty level. Wide characters and emoji are rejected so cells stay aligned.

The renderer assumes a terminal cell is about twice as tall as it is wide. Use `--cell-aspect` if your font differs.

## Themes and colors

Themes: `aurora` (cool galaxy A through white to warm galaxy B), `phosphor`, `amber`, `ice`, `mono`.

Color modes: `auto`, `truecolor`, `256`, `16`, `mono`.

`auto` uses truecolor when `COLORTERM` advertises it, 256-color for `*256color` terminals, 16-color otherwise, and no color under `NO_COLOR`. The field's tint channel carries a per-star palette coordinate: galaxy origin blended with a warmer inner-core tint, so the two galaxies start in different colors, cores brighten toward white, and colors blend where the galaxies mix.

## Simulation notes

- Particles are 2D and collisionless. Star particles are rendered; dark-matter particles only contribute gravity.
- The initial disc radius is sampled from a truncated exponential surface-density profile. Spiral arms are generated by a logarithmic perturbation with a configurable arm count, and barred presets add an elongated central density perturbation. Azimuthal velocities come from the enclosed mass of the disc and halo. The models are approximate, not research-grade.
- Collision presets use a Barnes–Hut quadtree with softening and a fixed global timestep. A preset's default step count and rendering pacing determine how fast simulated time advances per wall-clock second.
- Rotating presets replay their initial distributions as a rigid pattern rotation, with the satellite system's two centres orbiting each other. They are visual pattern scenes rather than N-body evolution, which is why their arms and bars persist for arbitrary recording lengths.
- The fade signal used by auto-stop and live rotation is the mean display-linear density multiplied by a reference Braille dot grid (120×40 cells). Since dithering lights a sub-cell with probability roughly proportional to density, this approximates the number of visible Braille dots without depending on the terminal size or field resolution.
- The default major merger reaches its first close passage after a few seconds and is visibly merged within roughly 10–20 seconds at 24 fps. `--slow` and a longer `--seconds` stretch that evolution over more output frames; clip length and preset determine how much later evolution is shown.
- There is no gas hydrodynamics, star formation, three-dimensional projection, or relativistic physics.

## Field and clip format

A display frame is `width × height` cells with a 16-bit display-linear density and an 8-bit tint. Live mode and recording share this stage. Tint is a palette coordinate, not RGB, so themes can change at playback time.

`.glx` is a small little-endian binary format:

- header: magic, version, dimensions, fps, frame count, chunk size, title;
- Zstd-compressed chunks of up to 24 frames;
- each frame: `u16` density array followed by `u8` tint array.

The reader validates geometry, frame counts, chunk lengths, and decompressed size, and reports truncated or malformed clips as errors. Playback decodes one chunk at a time and does not run physics.

## Development

```sh
cargo fmt
cargo test
cargo clippy --all-targets -- -D warnings
```

Tests cover the quadtree versus direct forces, leapfrog energy and momentum conservation, orbit stability, all preset initial conditions, rotating scenes, fade-based scene rotation, field projection and tint, the fade estimate, glyph layouts, palettes, and clip round-trips, early finishing, and corruption handling.
