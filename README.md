# asciilactic

A full-screen terminal screensaver that simulates two galaxies colliding, evolving, and merging, drawn with Braille dots, block characters, or ASCII. It can run the N-body simulation live or play back a clip that was simulated and recorded earlier.

```text
asciilactic live
```

## Features

- 2D self-gravitating N-body simulation: stars plus dark-matter halos, Barnes–Hut gravity, softened forces, and a kick-drift-kick leapfrog integrator.
- Four seeded presets: major merger, flyby, minor accretion, and head-on collision.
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
asciilactic live --preset major-merger --stars 4000 --halo 6000
asciilactic live --glyphs braille --theme aurora --color truecolor --fps 30
```

Useful live options:

| Option | Meaning |
|---|---|
| `--preset NAME` | `major-merger`, `flyby`, `minor-accretion`, `head-on` |
| `--seed N` | Initial-condition seed |
| `--stars N` | Total star particles (default 6,000 for every preset) |
| `--halo N` | Total dark-matter particles (default 8,000) |
| `--fps N` | Display and simulation frame rate, 1–60 (default 24) |
| `--steps-per-frame N` | Simulation steps per displayed frame, 1–10 |
| `--field WxH` | Simulation field resolution (default `256x144`) |
| `--cell-aspect R` | Terminal cell height/width ratio (default 2.0) |

If a machine cannot compute a new frame within the frame interval, simulated time simply advances more slowly. There is no catch-up loop and no dropped physics steps.

### Record

Recording runs the same simulation offline, with more particles by default, and writes frames to a clip:

```sh
asciilactic record --preset major-merger --seed 42 --seconds 30 -o merger.glx
asciilactic record --preset flyby --seconds 20 --stars 12000 --halo 14000 -o flyby.glx
```

Defaults: 30 seconds at 24 fps, `256x144` field, 18,000 star particles and 16,000 dark-matter particles (3× and 2× the live counts). Override with `--stars`, `--halo`, `--steps-per-frame`, `--field`, and `--fps`.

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

`auto` uses truecolor when `COLORTERM` advertises it, 256-color for `*256color` terminals, 16-color otherwise, and no color under `NO_COLOR`. The field's tint channel records which galaxy a star came from, so the two galaxies start in different colors and blend where they mix.

## Simulation notes

- Particles are 2D and collisionless. Star particles are rendered; dark-matter particles only contribute gravity.
- The initial disc radius is sampled from a truncated exponential surface-density profile, with a two-armed logarithmic spiral perturbation, and azimuthal velocities come from the enclosed mass of the disc and halo. The models are approximate, not research-grade.
- Gravity uses a Barnes–Hut quadtree with softening and a fixed global timestep. A preset's default step count and rendering pacing determine how fast simulated time advances per wall-clock second.
- The default major merger reaches its first close passage after a few seconds and is visibly merged within roughly 10–20 seconds at 24 fps. Clip length and preset determine how much later evolution is shown.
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

Tests cover the quadtree versus direct forces, leapfrog energy and momentum conservation, orbit stability, preset initial conditions, field projection and tint, glyph layouts, palettes, and clip round-trips and corruption handling.
