use crate::field::DisplayField;
use ratatui::style::Color;
use std::str::FromStr;
use unicode_width::UnicodeWidthChar;

const ASCII_RAMP: &str = " .:-=+*#%@";
const BLOCK_RAMP: &str = " ░▒▓█";
const BAR_RAMP: &str = " ▁▂▃▄▅▆▇█";

// Braille dot bits by [row][column], in Unicode's dot order.
const BRAILLE_BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

// Bits: top-left, top-right, bottom-left, bottom-right.
const QUADRANT_CHARS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];

const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlyphMode {
    Braille,
    Quadrant,
    Blocks,
    Bars,
    Ascii,
    Custom(String),
}

impl GlyphMode {
    pub fn name(&self) -> String {
        match self {
            Self::Braille => "braille".to_string(),
            Self::Quadrant => "quadrant".to_string(),
            Self::Blocks => "blocks".to_string(),
            Self::Bars => "bars".to_string(),
            Self::Ascii => "ascii".to_string(),
            Self::Custom(_) => "custom".to_string(),
        }
    }

    pub fn cycle(&self) -> Self {
        match self {
            Self::Braille => Self::Quadrant,
            Self::Quadrant => Self::Blocks,
            Self::Blocks => Self::Bars,
            Self::Bars => Self::Ascii,
            Self::Ascii => Self::Braille,
            Self::Custom(_) => Self::Braille,
        }
    }
}

fn validate_ramp(ramp: &str) -> std::result::Result<(), String> {
    let chars: Vec<char> = ramp.chars().collect();
    if chars.len() < 2 {
        return Err("custom ramp needs at least two glyphs".to_string());
    }
    if !chars.iter().any(|c| !c.is_whitespace()) {
        return Err("custom ramp needs at least one visible glyph".to_string());
    }
    for c in &chars {
        if c.is_control() || UnicodeWidthChar::width(*c) != Some(1) {
            return Err(format!(
                "glyph {c:?} is not a single-width printable character"
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlyphArg {
    Auto,
    Mode(GlyphMode),
}

impl FromStr for GlyphArg {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        let lower = s.to_ascii_lowercase();
        if lower == "auto" {
            return Ok(Self::Auto);
        }
        if let Some(ramp) = s.strip_prefix("custom:") {
            validate_ramp(ramp)?;
            return Ok(Self::Mode(GlyphMode::Custom(ramp.to_string())));
        }
        let mode = match lower.as_str() {
            "braille" | "dots" => GlyphMode::Braille,
            "quadrant" | "quadrants" => GlyphMode::Quadrant,
            "blocks" | "block" | "shades" => GlyphMode::Blocks,
            "bars" | "bar" => GlyphMode::Bars,
            "ascii" => GlyphMode::Ascii,
            _ => {
                return Err(format!(
                    "unknown glyph style '{s}' (choose auto, braille, quadrant, blocks, bars, ascii, or custom:...)"
                ))
            }
        };
        Ok(Self::Mode(mode))
    }
}

impl GlyphArg {
    pub fn resolve(&self) -> GlyphMode {
        match self {
            Self::Auto => detect_auto_glyph(),
            Self::Mode(mode) => mode.clone(),
        }
    }
}

fn locale_is_utf8() -> bool {
    for key in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() {
                let lower = value.to_ascii_lowercase();
                return lower.contains("utf-8") || lower.contains("utf8");
            }
        }
    }
    false
}

pub fn detect_auto_glyph() -> GlyphMode {
    let term = std::env::var("TERM").unwrap_or_default();
    if term == "linux" || term == "dumb" || !locale_is_utf8() {
        GlyphMode::Ascii
    } else {
        GlyphMode::Braille
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Aurora,
    Phosphor,
    Amber,
    Ice,
    Mono,
}

impl Theme {
    pub fn name(self) -> &'static str {
        match self {
            Self::Aurora => "aurora",
            Self::Phosphor => "phosphor",
            Self::Amber => "amber",
            Self::Ice => "ice",
            Self::Mono => "mono",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Aurora => Self::Phosphor,
            Self::Phosphor => Self::Amber,
            Self::Amber => Self::Ice,
            Self::Ice => Self::Mono,
            Self::Mono => Self::Aurora,
        }
    }

    pub fn rgb(self, tint: f32, density: f32) -> [u8; 3] {
        let t = tint.clamp(0.0, 1.0);
        let d = density.clamp(0.0, 1.0);
        match self {
            Self::Aurora => {
                let stops = [
                    (0.0f32, [0.34f32, 0.56, 1.0]),
                    (0.33, [0.32, 0.86, 0.98]),
                    (0.5, [1.0, 0.96, 0.88]),
                    (0.67, [1.0, 0.78, 0.42]),
                    (1.0, [1.0, 0.38, 0.32]),
                ];
                let c = gradient(&stops, t);
                let b = 0.72 + 0.28 * d;
                scale_rgb(c, b)
            }
            Self::Phosphor => {
                let b = 0.42 + 0.58 * d;
                scale_rgb([0.26, 1.0, 0.46], b)
            }
            Self::Amber => {
                let b = 0.42 + 0.58 * d;
                scale_rgb([1.0, 0.62, 0.20], b)
            }
            Self::Ice => {
                let c = gradient(
                    &[
                        (0.0, [0.28, 0.62, 1.0]),
                        (0.5, [0.48, 0.9, 1.0]),
                        (1.0, [0.88, 0.92, 1.0]),
                    ],
                    t,
                );
                let b = 0.65 + 0.35 * d;
                scale_rgb(c, b)
            }
            Self::Mono => {
                let b = 0.45 + 0.55 * d;
                let v = (b * 255.0).round().clamp(0.0, 255.0) as u8;
                [v, v, v]
            }
        }
    }
}

fn gradient(stops: &[(f32, [f32; 3])], t: f32) -> [f32; 3] {
    if t <= stops[0].0 {
        return stops[0].1;
    }
    for pair in stops.windows(2) {
        let (p0, c0) = pair[0];
        let (p1, c1) = pair[1];
        if t <= p1 {
            let u = ((t - p0) / (p1 - p0).max(1e-6)).clamp(0.0, 1.0);
            return [
                c0[0] + (c1[0] - c0[0]) * u,
                c0[1] + (c1[1] - c0[1]) * u,
                c0[2] + (c1[2] - c0[2]) * u,
            ];
        }
    }
    stops[stops.len() - 1].1
}

fn scale_rgb(c: [f32; 3], b: f32) -> [u8; 3] {
    [
        (c[0] * b * 255.0).round().clamp(0.0, 255.0) as u8,
        (c[1] * b * 255.0).round().clamp(0.0, 255.0) as u8,
        (c[2] * b * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

impl FromStr for Theme {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "aurora" => Ok(Self::Aurora),
            "phosphor" | "green" => Ok(Self::Phosphor),
            "amber" => Ok(Self::Amber),
            "ice" | "blue" => Ok(Self::Ice),
            "mono" | "monochrome" => Ok(Self::Mono),
            other => Err(format!(
                "unknown theme '{other}' (choose aurora, phosphor, amber, ice, mono)"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorArg {
    Auto,
    TrueColor,
    Ansi256,
    Ansi16,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    TrueColor,
    Ansi256,
    Ansi16,
    Mono,
}

impl ColorArg {
    pub fn resolve(self) -> ColorMode {
        match self {
            Self::Auto => detect_color_mode(),
            Self::TrueColor => ColorMode::TrueColor,
            Self::Ansi256 => ColorMode::Ansi256,
            Self::Ansi16 => ColorMode::Ansi16,
            Self::Mono => ColorMode::Mono,
        }
    }
}

impl FromStr for ColorArg {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "truecolor" | "true-colour" | "24bit" | "rgb" => Ok(Self::TrueColor),
            "256" | "ansi256" => Ok(Self::Ansi256),
            "16" | "ansi16" => Ok(Self::Ansi16),
            "mono" | "none" | "off" => Ok(Self::Mono),
            other => Err(format!(
                "unknown color mode '{other}' (choose auto, truecolor, 256, 16, mono)"
            )),
        }
    }
}

impl ColorMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::TrueColor => "truecolor",
            Self::Ansi256 => "256",
            Self::Ansi16 => "16",
            Self::Mono => "mono",
        }
    }

    pub fn to_color(self, rgb: [u8; 3]) -> Color {
        match self {
            Self::Mono => Color::Reset,
            Self::TrueColor => Color::Rgb(rgb[0], rgb[1], rgb[2]),
            Self::Ansi256 => Color::Indexed(nearest_256(rgb)),
            Self::Ansi16 => Color::Indexed(nearest_16(rgb)),
        }
    }
}

fn detect_color_mode() -> ColorMode {
    if std::env::var_os("NO_COLOR")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
    {
        return ColorMode::Mono;
    }
    let colorterm = std::env::var("COLORTERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if colorterm.contains("truecolor") || colorterm.contains("24bit") {
        return ColorMode::TrueColor;
    }
    let term = std::env::var("TERM").unwrap_or_default();
    if term == "dumb" {
        return ColorMode::Mono;
    }
    if term.contains("256color") {
        return ColorMode::Ansi256;
    }
    ColorMode::Ansi16
}

fn nearest_256(rgb: [u8; 3]) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let pick = |v: u8| -> usize {
        if v < 48 {
            0
        } else if v < 115 {
            1
        } else if v < 155 {
            2
        } else if v < 195 {
            3
        } else if v < 235 {
            4
        } else {
            5
        }
    };
    let ri = pick(rgb[0]);
    let gi = pick(rgb[1]);
    let bi = pick(rgb[2]);
    let cube_rgb = [LEVELS[ri], LEVELS[gi], LEVELS[bi]];
    let cube_idx = 16 + (36 * ri + 6 * gi + bi) as u8;

    let avg = (rgb[0] as u32 + rgb[1] as u32 + rgb[2] as u32) / 3;
    let gray_step = if avg <= 8 {
        0u32
    } else if avg >= 238 {
        23
    } else {
        ((avg - 8 + 5) / 10).min(23)
    };
    let gray = (8 + 10 * gray_step) as u8;
    let gray_idx = 232 + gray_step as u8;

    let dist = |a: [u8; 3], b: [u8; 3]| -> i32 {
        let dr = a[0] as i32 - b[0] as i32;
        let dg = a[1] as i32 - b[1] as i32;
        let db = a[2] as i32 - b[2] as i32;
        dr * dr + dg * dg + db * db
    };
    if dist(gray_rgb(gray), rgb) < dist(cube_rgb, rgb) {
        gray_idx
    } else {
        cube_idx
    }
}

fn gray_rgb(gray: u8) -> [u8; 3] {
    [gray, gray, gray]
}

fn nearest_16(rgb: [u8; 3]) -> u8 {
    const PALETTE: [[u8; 3]; 16] = [
        [0, 0, 0],
        [128, 0, 0],
        [0, 128, 0],
        [128, 128, 0],
        [0, 0, 128],
        [128, 0, 128],
        [0, 128, 128],
        [192, 192, 192],
        [128, 128, 128],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    let mut best = 0u8;
    let mut best_dist = i32::MAX;
    for (i, c) in PALETTE.iter().enumerate() {
        let dr = rgb[0] as i32 - c[0] as i32;
        let dg = rgb[1] as i32 - c[1] as i32;
        let db = rgb[2] as i32 - c[2] as i32;
        let d = dr * dr + dg * dg + db * db;
        if d < best_dist {
            best_dist = d;
            best = i as u8;
        }
    }
    best
}

#[derive(Clone, Copy, Debug)]
pub struct GlyphCell {
    pub ch: char,
    pub density: f32,
    pub tint: f32,
}

impl GlyphCell {
    pub const BLANK: Self = Self {
        ch: ' ',
        density: 0.0,
        tint: 0.5,
    };
}

#[derive(Clone, Debug)]
pub struct GlyphGrid {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<GlyphCell>,
}

impl GlyphGrid {
    pub fn blank(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![GlyphCell::BLANK; width * height],
        }
    }

    pub fn cell(&self, x: usize, y: usize) -> GlyphCell {
        self.cells[y * self.width + x]
    }
}

fn bayer_threshold(x: usize, y: usize) -> f32 {
    (BAYER[y & 3][x & 3] as f32 + 0.5) / 16.0
}

fn sample_density(field: &DisplayField, u: f32, v: f32) -> f32 {
    let w = field.width;
    let h = field.height;
    if w == 0 || h == 0 || !field.is_valid() {
        return 0.0;
    }
    let wf = w as f32;
    let hf = h as f32;
    let px = (u.clamp(0.0, 1.0) * wf - 0.5).clamp(0.0, wf - 1.0);
    let py = (v.clamp(0.0, 1.0) * hf - 0.5).clamp(0.0, hf - 1.0);
    let x0 = px.floor() as usize;
    let y0 = py.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = px - x0 as f32;
    let ty = py - y0 as f32;
    let d = |x: usize, y: usize| field.density[y * w + x] as f32 / 65535.0;
    let d00 = d(x0, y0);
    let d10 = d(x1, y0);
    let d01 = d(x0, y1);
    let d11 = d(x1, y1);
    (d00 * (1.0 - tx) + d10 * tx) * (1.0 - ty) + (d01 * (1.0 - tx) + d11 * tx) * ty
}

fn sample_tint(field: &DisplayField, u: f32, v: f32) -> f32 {
    let w = field.width;
    let h = field.height;
    if w == 0 || h == 0 || !field.is_valid() {
        return 0.5;
    }
    let wf = w as f32;
    let hf = h as f32;
    let px = (u.clamp(0.0, 1.0) * wf - 0.5).clamp(0.0, wf - 1.0);
    let py = (v.clamp(0.0, 1.0) * hf - 0.5).clamp(0.0, hf - 1.0);
    let x0 = px.floor() as usize;
    let y0 = py.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = px - x0 as f32;
    let ty = py - y0 as f32;
    let t = |x: usize, y: usize| field.tint[y * w + x] as f32 / 255.0;
    let t00 = t(x0, y0);
    let t10 = t(x1, y0);
    let t01 = t(x0, y1);
    let t11 = t(x1, y1);
    (t00 * (1.0 - tx) + t10 * tx) * (1.0 - ty) + (t01 * (1.0 - tx) + t11 * tx) * ty
}

fn fit_viewport(
    field_aspect: f32,
    cols: usize,
    rows: usize,
    cell_aspect: f32,
) -> (usize, usize, usize, usize) {
    let cols_f = cols as f32;
    let rows_f = rows as f32;
    let mut w = cols_f;
    let mut h = w / (field_aspect * cell_aspect).max(1e-4);
    if h > rows_f {
        h = rows_f;
        w = h * field_aspect * cell_aspect;
    }
    let w_i = w.round().clamp(1.0, cols_f) as usize;
    let h_i = h.round().clamp(1.0, rows_f) as usize;
    let x0 = (cols - w_i) / 2;
    let y0 = (rows - h_i) / 2;
    (x0, y0, w_i, h_i)
}

fn ramp_index(ramp: &[char], v: f32, blank_level: bool) -> usize {
    let n = ramp.len();
    let v = v.clamp(0.0, 1.0);
    let idx = if blank_level {
        (v * (n.saturating_sub(1)) as f32).ceil() as usize
    } else {
        ((v * n as f32).ceil() as usize).saturating_sub(1)
    };
    idx.min(n.saturating_sub(1))
}

pub fn rasterize(
    field: &DisplayField,
    width: usize,
    height: usize,
    cell_aspect: f32,
    mode: &GlyphMode,
) -> GlyphGrid {
    let mut grid = GlyphGrid::blank(width, height);
    if width == 0 || height == 0 || !field.is_valid() {
        return grid;
    }

    let cell_aspect = if cell_aspect.is_finite() && cell_aspect > 0.0 {
        cell_aspect
    } else {
        2.0
    };
    let field_aspect = field.width as f32 / field.height as f32;
    let (x0, y0, vw, vh) = fit_viewport(field_aspect, width, height, cell_aspect);
    let rw = vw as f32;
    let rh = vh as f32;

    match mode {
        GlyphMode::Braille => {
            for cy in 0..vh {
                for cx in 0..vw {
                    let mut mask = 0u8;
                    let mut density_sum = 0.0f32;
                    let mut tint_sum = 0.0f32;
                    let mut lit_density = 0.0f32;

                    for (row, bit_row) in BRAILLE_BITS.iter().enumerate() {
                        for (col, &bit) in bit_row.iter().enumerate() {
                            let lx = (col as f32 + 0.5) / 2.0;
                            let ly = (row as f32 + 0.5) / 4.0;
                            let u = (cx as f32 + lx) / rw;
                            let v = (cy as f32 + ly) / rh;
                            let d = sample_density(field, u, v);
                            density_sum += d;
                            let rx = (x0 + cx) * 2 + col;
                            let ry = (y0 + cy) * 4 + row;
                            if d > bayer_threshold(rx, ry) {
                                mask |= bit;
                                lit_density += d;
                                tint_sum += d * sample_tint(field, u, v);
                            }
                        }
                    }

                    if mask != 0 {
                        let cell = GlyphCell {
                            ch: char::from_u32(0x2800 + mask as u32).unwrap_or(' '),
                            density: density_sum / 8.0,
                            tint: if lit_density > 0.0 {
                                tint_sum / lit_density
                            } else {
                                0.5
                            },
                        };
                        grid.cells[(y0 + cy) * width + (x0 + cx)] = cell;
                    }
                }
            }
        }
        GlyphMode::Quadrant => {
            for cy in 0..vh {
                for cx in 0..vw {
                    let mut mask = 0usize;
                    let mut density_sum = 0.0f32;
                    let mut tint_sum = 0.0f32;
                    let mut lit_density = 0.0f32;

                    for row in 0..2 {
                        for col in 0..2 {
                            let lx = (col as f32 + 0.5) / 2.0;
                            let ly = (row as f32 + 0.5) / 2.0;
                            let u = (cx as f32 + lx) / rw;
                            let v = (cy as f32 + ly) / rh;
                            let d = sample_density(field, u, v);
                            density_sum += d;
                            let rx = (x0 + cx) * 2 + col;
                            let ry = (y0 + cy) * 2 + row;
                            if d > bayer_threshold(rx, ry) {
                                mask |= 1usize << (row * 2 + col);
                                lit_density += d;
                                tint_sum += d * sample_tint(field, u, v);
                            }
                        }
                    }

                    if mask != 0 {
                        let cell = GlyphCell {
                            ch: QUADRANT_CHARS[mask],
                            density: density_sum / 4.0,
                            tint: if lit_density > 0.0 {
                                tint_sum / lit_density
                            } else {
                                0.5
                            },
                        };
                        grid.cells[(y0 + cy) * width + (x0 + cx)] = cell;
                    }
                }
            }
        }
        GlyphMode::Blocks | GlyphMode::Bars | GlyphMode::Ascii | GlyphMode::Custom(_) => {
            let ramp: Vec<char> = match mode {
                GlyphMode::Blocks => BLOCK_RAMP.chars().collect(),
                GlyphMode::Bars => BAR_RAMP.chars().collect(),
                GlyphMode::Ascii => ASCII_RAMP.chars().collect(),
                GlyphMode::Custom(s) => s.chars().collect(),
                _ => unreachable!(),
            };
            let blank_level = ramp.first().map(|c| c.is_whitespace()).unwrap_or(false);

            for cy in 0..vh {
                for cx in 0..vw {
                    let mut density_sum = 0.0f32;
                    let mut tint_sum = 0.0f32;
                    for sy in 0..2 {
                        for sx in 0..2 {
                            let lx = (sx as f32 + 0.5) / 2.0;
                            let ly = (sy as f32 + 0.5) / 2.0;
                            let u = (cx as f32 + lx) / rw;
                            let v = (cy as f32 + ly) / rh;
                            let d = sample_density(field, u, v);
                            density_sum += d;
                            tint_sum += d * sample_tint(field, u, v);
                        }
                    }
                    let density = density_sum / 4.0;
                    if density_sum <= 1e-6 {
                        continue;
                    }
                    let ch = ramp[ramp_index(&ramp, density, blank_level)];
                    if ch == ' ' {
                        continue;
                    }
                    let cell = GlyphCell {
                        ch,
                        density,
                        tint: (tint_sum / density_sum).clamp(0.0, 1.0),
                    };
                    grid.cells[(y0 + cy) * width + (x0 + cx)] = cell;
                }
            }
        }
    }

    grid
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uniform_field(width: usize, height: usize, value: f32, tint: f32) -> DisplayField {
        let n = width * height;
        DisplayField {
            width,
            height,
            density: vec![(value.clamp(0.0, 1.0) * 65535.0).round() as u16; n],
            tint: vec![(tint.clamp(0.0, 1.0) * 255.0).round() as u8; n],
        }
    }

    #[test]
    fn glyph_arguments_parse() {
        assert_eq!(
            "braille".parse::<GlyphArg>().unwrap(),
            GlyphArg::Mode(GlyphMode::Braille)
        );
        assert_eq!(
            "dots".parse::<GlyphArg>().unwrap(),
            GlyphArg::Mode(GlyphMode::Braille)
        );
        assert_eq!(
            "ascii".parse::<GlyphArg>().unwrap(),
            GlyphArg::Mode(GlyphMode::Ascii)
        );
        assert_eq!(
            "custom:·•●".parse::<GlyphArg>().unwrap(),
            GlyphArg::Mode(GlyphMode::Custom("·•●".to_string()))
        );
        assert!("custom:x".parse::<GlyphArg>().is_err());
        assert!("custom:😀😀".parse::<GlyphArg>().is_err());
        assert!("custom:  ".parse::<GlyphArg>().is_err());
        assert!("pixels".parse::<GlyphArg>().is_err());
    }

    #[test]
    fn themes_and_colors_parse() {
        assert_eq!("amber".parse::<Theme>().unwrap(), Theme::Amber);
        assert_eq!("green".parse::<Theme>().unwrap(), Theme::Phosphor);
        assert_eq!("24bit".parse::<ColorArg>().unwrap(), ColorArg::TrueColor);
        assert_eq!("256".parse::<ColorArg>().unwrap(), ColorArg::Ansi256);
        assert!("neon".parse::<Theme>().is_err());
        assert!("cmyk".parse::<ColorArg>().is_err());
    }

    #[test]
    fn full_bright_cells_use_ramp_maxima() {
        let braille = rasterize(
            &uniform_field(2, 4, 1.0, 0.5),
            1,
            1,
            2.0,
            &GlyphMode::Braille,
        );
        assert_eq!(braille.cell(0, 0).ch, '⣿');

        let quad = rasterize(
            &uniform_field(2, 2, 1.0, 0.5),
            1,
            1,
            2.0,
            &GlyphMode::Quadrant,
        );
        assert_eq!(quad.cell(0, 0).ch, '█');

        for mode in [
            GlyphMode::Blocks,
            GlyphMode::Bars,
            GlyphMode::Ascii,
            GlyphMode::Custom("·•●".to_string()),
        ] {
            let grid = rasterize(&uniform_field(4, 4, 1.0, 0.5), 2, 2, 2.0, &mode);
            let expected = match mode {
                GlyphMode::Blocks => '█',
                GlyphMode::Bars => '█',
                GlyphMode::Ascii => '@',
                GlyphMode::Custom(_) => '●',
                _ => unreachable!(),
            };
            assert_eq!(grid.cell(0, 0).ch, expected, "mode {mode:?}");
        }
    }

    #[test]
    fn dark_fields_render_blank() {
        let field = uniform_field(16, 16, 0.0, 0.5);
        for mode in [
            GlyphMode::Braille,
            GlyphMode::Quadrant,
            GlyphMode::Blocks,
            GlyphMode::Bars,
            GlyphMode::Ascii,
            GlyphMode::Custom("·•●".to_string()),
        ] {
            let grid = rasterize(&field, 20, 10, 2.0, &mode);
            assert!(
                grid.cells.iter().all(|c| c.ch == ' '),
                "mode {mode:?} should be blank"
            );
        }
    }

    #[test]
    fn wide_terminal_letterboxes_a_nonmatching_field() {
        let field = uniform_field(32, 32, 1.0, 0.5);
        let grid = rasterize(&field, 20, 10, 2.0, &GlyphMode::Ascii);
        // Square field in a 20x10 cell screen (physical aspect 1:1) fills every cell.
        assert!(grid.cells.iter().all(|c| c.ch == '@'));

        let grid = rasterize(&field, 40, 10, 2.0, &GlyphMode::Ascii);
        // Physical screen aspect is 2:1, so a square field leaves blank side margins.
        assert!(grid.cell(0, 5).ch == ' ');
        assert!(grid.cell(39, 5).ch == ' ');
        assert!(grid.cell(20, 5).ch == '@');
    }

    #[test]
    fn palette_quantizers_pick_sensible_indices() {
        assert_eq!(nearest_256([0, 0, 0]), 16);
        assert_eq!(nearest_256([255, 255, 255]), 231);
        assert_eq!(nearest_256([128, 128, 128]), 244);
        assert_eq!(nearest_16([255, 0, 0]), 9);
        assert_eq!(nearest_16([0, 0, 0]), 0);
    }

    #[test]
    fn themes_are_non_black_for_visible_cells() {
        for theme in [
            Theme::Aurora,
            Theme::Phosphor,
            Theme::Amber,
            Theme::Ice,
            Theme::Mono,
        ] {
            let c = theme.rgb(0.5, 0.8);
            assert!(c.iter().any(|v| *v > 80), "theme {:?} gave {c:?}", theme);
        }
    }

    #[test]
    fn braille_glyph_has_expected_codepoint_range() {
        let grid = rasterize(
            &uniform_field(2, 4, 1.0, 0.5),
            1,
            1,
            2.0,
            &GlyphMode::Braille,
        );
        let cp = grid.cell(0, 0).ch as u32;
        assert!((0x2800..=0x28FF).contains(&cp));
    }
}
