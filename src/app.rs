use crate::field::DisplayField;
use crate::glyph::{rasterize, ColorMode, GlyphMode, Theme};
use crate::source::FrameSource;
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct VisualSettings {
    pub glyphs: GlyphMode,
    pub theme: Theme,
    pub color: ColorMode,
    pub cell_aspect: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AppOptions {
    pub exit_on_any_key: bool,
    pub ignore_input: bool,
}

pub fn run(
    source: &mut dyn FrameSource,
    settings: &mut VisualSettings,
    options: AppOptions,
) -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run_inner(&mut terminal, source, settings, options);
    ratatui::restore();
    result
}

#[cfg(unix)]
fn install_signal_flags() -> Result<Arc<AtomicBool>> {
    use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGTERM};
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGTERM, SIGHUP, SIGINT] {
        signal_hook::flag::register(signal, Arc::clone(&stop))?;
    }
    Ok(stop)
}

#[cfg(not(unix))]
fn install_signal_flags() -> Result<Arc<AtomicBool>> {
    Ok(Arc::new(AtomicBool::new(false)))
}

fn is_ctrl_c(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
}

fn run_inner(
    terminal: &mut ratatui::DefaultTerminal,
    source: &mut dyn FrameSource,
    settings: &mut VisualSettings,
    options: AppOptions,
) -> Result<()> {
    let stop = install_signal_flags()?;
    let mut paused = false;
    let mut show_help = false;
    let mut field: Option<DisplayField> = None;
    let mut dirty = true;
    let mut next_tick = Instant::now();

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }

        while event::poll(Duration::ZERO)? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press && !options.ignore_input => {
                    if options.exit_on_any_key || is_ctrl_c(&key) {
                        return Ok(());
                    }
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                        KeyCode::Char(' ') => {
                            paused = !paused;
                            if !paused {
                                next_tick = Instant::now();
                            }
                            dirty = true;
                        }
                        KeyCode::Char('g') => {
                            settings.glyphs = settings.glyphs.cycle();
                            dirty = true;
                        }
                        KeyCode::Char('t') => {
                            settings.theme = settings.theme.cycle();
                            dirty = true;
                        }
                        KeyCode::Char('?') | KeyCode::Char('h') => {
                            show_help = !show_help;
                            dirty = true;
                        }
                        KeyCode::Char('n') => {
                            source.next_scene()?;
                            field = None;
                            paused = false;
                            show_help = false;
                            next_tick = Instant::now();
                            dirty = true;
                        }
                        _ => {}
                    }
                }
                Event::Resize(_, _) => {
                    dirty = true;
                }
                _ => {}
            }
        }

        let now = Instant::now();
        if !paused && now >= next_tick {
            match source.next_frame()? {
                Some(frame) => {
                    field = Some(frame);
                    dirty = true;
                }
                None => break,
            }
            let interval = Duration::from_secs_f64(1.0 / source.fps().max(1) as f64);
            next_tick = Instant::now() + interval;
        }

        if dirty {
            if let Some(frame) = field.as_ref() {
                let status = source.status();
                terminal.draw(|ui| {
                    draw_screen(ui, frame, settings, show_help, paused, &status);
                })?;
                dirty = false;
            }
        }

        let now = Instant::now();
        let wait = if paused || field.is_none() || dirty {
            Duration::from_millis(50)
        } else {
            next_tick
                .saturating_duration_since(now)
                .min(Duration::from_millis(50))
        };
        event::poll(wait)?;
    }

    Ok(())
}

fn draw_screen(
    frame: &mut Frame,
    field: &DisplayField,
    settings: &VisualSettings,
    show_help: bool,
    paused: bool,
    status: &str,
) {
    let area = frame.area();
    frame.render_widget(Clear, area);
    if area.width == 0 || area.height == 0 {
        return;
    }

    let grid = rasterize(
        field,
        area.width as usize,
        area.height as usize,
        settings.cell_aspect,
        &settings.glyphs,
    );

    {
        let buffer = frame.buffer_mut();
        for gy in 0..grid.height {
            for gx in 0..grid.width {
                let cell = grid.cell(gx, gy);
                if cell.ch == ' ' {
                    continue;
                }
                let rgb = settings.theme.rgb(cell.tint, cell.density);
                let color = settings.color.to_color(rgb);
                let mut tmp = [0u8; 4];
                let symbol = cell.ch.encode_utf8(&mut tmp);
                buffer.set_string(
                    area.x + gx as u16,
                    area.y + gy as u16,
                    symbol,
                    Style::default().fg(color),
                );
            }
        }
    }

    if paused {
        draw_paused_badge(frame, area);
    }
    if show_help {
        draw_help(frame, area, settings, status);
    }
}

fn draw_paused_badge(frame: &mut Frame, area: Rect) {
    if area.width < 12 || area.height == 0 {
        return;
    }
    let rect = Rect::new(area.x + 1, area.y, 8, 1);
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(" PAUSED ").style(
            Style::default()
                .fg(Color::Black)
                .bg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ),
        rect,
    );
}

fn draw_help(frame: &mut Frame, area: Rect, settings: &VisualSettings, status: &str) {
    if area.width < 34 || area.height < 8 {
        return;
    }
    let width = area.width.min(84);
    let height = area.height.min(9);
    let x = area.x + (area.width - width) / 2;
    let y = area.y + (area.height - height) / 2;
    let rect = Rect::new(x, y, width, height);

    let lines = vec![
        Line::from("q / Esc  quit      space  pause      n  next scene"),
        Line::from("g        glyphs    t      theme      ?  close help"),
        Line::from(""),
        Line::from(format!("scene:  {status}")),
        Line::from(format!(
            "glyphs: {}   theme: {}   color: {}",
            settings.glyphs.name(),
            settings.theme.name(),
            settings.color.name()
        )),
    ];

    frame.render_widget(Clear, rect);
    let block = Block::default()
        .title(" asciilactic ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let paragraph = Paragraph::new(lines)
        .block(block)
        .style(Style::default().fg(Color::Gray))
        .wrap(Wrap { trim: true });
    frame.render_widget(paragraph, rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_c_is_recognized() {
        let ev = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(is_ctrl_c(&ev));
        let ev = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
        assert!(!is_ctrl_c(&ev));
    }
}
