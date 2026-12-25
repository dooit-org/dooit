//! A one-column vertical scrollbar, drawn like Textual's
//!
//! A port of Textual's `ScrollBarRender.render_bar`: the thumb's ends use
//! eighth-block glyphs so it moves smoothly. Dooit's styles give every
//! scrollbar a `background3` track and a `primary` thumb.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

/// Glyphs for the thumb's ends, from Textual
const BARS: [&str; 8] = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", " "];

/// What scrolls: `virtual_size` lines in all, `window` of them shown,
/// starting at line `position`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scroll {
    pub virtual_size: usize,
    pub window: usize,
    pub position: usize,
}

/// Draws the scrollbar down the one-column `area`
pub fn draw(buffer: &mut Buffer, area: Rect, scroll: Scroll, track: Color, thumb: Color) {
    let size = area.height as usize;
    let back = Style::new().bg(track);
    let mut cells = vec![(" ", back); size];

    let Scroll {
        virtual_size,
        window,
        ..
    } = scroll;
    if window > 0 && size > 0 && virtual_size > 0 && size != virtual_size {
        let len_bars = BARS.len() as f64;
        let bar_ratio = virtual_size as f64 / size as f64;
        let thumb_size = (window as f64 / bar_ratio).max(1.0);
        // Textual never scrolls past the end; clamp a row-based offset that would
        let max_position = virtual_size.saturating_sub(window);
        let position_ratio = if max_position == 0 {
            0.0
        } else {
            scroll.position.min(max_position) as f64 / max_position as f64
        };
        let position = (size as f64 - thumb_size) * position_ratio;

        let start = (position * len_bars) as usize;
        let end = start + (thumb_size * len_bars).ceil() as usize;
        let (start_index, start_bar) = (start / BARS.len(), start % BARS.len());
        let (end_index, end_bar) = (end / BARS.len(), end % BARS.len());

        let body = Style::new().bg(thumb).fg(track);
        for cell in cells.iter_mut().take(end_index.min(size)).skip(start_index) {
            *cell = (" ", body);
        }
        if start_index < size {
            let glyph = BARS[BARS.len() - 1 - start_bar];
            if glyph != " " {
                cells[start_index] = (glyph, Style::new().bg(track).fg(thumb));
            }
        }
        if end_index < size {
            let glyph = BARS[BARS.len() - 1 - end_bar];
            if glyph != " " {
                // Textual draws the tail reversed
                cells[end_index] = (glyph, Style::new().bg(thumb).fg(track));
            }
        }
    }

    for (i, (symbol, style)) in cells.into_iter().enumerate() {
        let cell = &mut buffer[(area.x, area.y + i as u16)];
        cell.reset();
        cell.set_symbol(symbol).set_style(style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: Color = Color::Rgb(1, 1, 1);
    const THUMB: Color = Color::Rgb(2, 2, 2);

    fn bar(size: u16, virtual_size: usize, window: usize, position: usize) -> Vec<String> {
        let area = Rect::new(0, 0, 1, size);
        let mut buffer = Buffer::empty(area);
        let scroll = Scroll {
            virtual_size,
            window,
            position,
        };
        draw(&mut buffer, area, scroll, TRACK, THUMB);
        (0..size)
            .map(|y| {
                let cell = &buffer[(0, y)];
                let kind = match (cell.bg, cell.fg) {
                    (THUMB, TRACK) => "T",
                    (TRACK, THUMB) => "t",
                    (TRACK, _) => "_",
                    _ => "?",
                };
                format!("{kind}{}", cell.symbol())
            })
            .collect()
    }

    /// (bar height, lines, window, position) and the cells expected
    type Case = ((u16, usize, usize, usize), &'static [&'static str]);

    #[test]
    fn matches_textual() {
        // expected values from Textual's own `render_bar`
        let cases: [Case; 6] = [
            ((7, 16, 7, 0), &["T ", "T ", "T ", "T▇", "_ ", "_ ", "_ "]),
            ((7, 20, 7, 0), &["T ", "T ", "T▄", "_ ", "_ ", "_ ", "_ "]),
            ((7, 20, 7, 13), &["_ ", "_ ", "_ ", "_ ", "t▄", "T ", "T "]),
            (
                (20, 48, 20, 3),
                &[
                    "_ ", "t▇", "T ", "T ", "T ", "T ", "T ", "T ", "T ", "T▄", "_ ", "_ ", "_ ",
                    "_ ", "_ ", "_ ", "_ ", "_ ", "_ ", "_ ",
                ],
            ),
            (
                (9, 30, 9, 7),
                &["_ ", "_ ", "T ", "T ", "T▂", "_ ", "_ ", "_ ", "_ "],
            ),
            ((5, 6, 5, 1), &["t▂", "T ", "T ", "T ", "T "]),
        ];
        for ((size, virtual_size, window, position), expected) in cases {
            assert_eq!(
                bar(size, virtual_size, window, position),
                expected,
                "{size} {virtual_size} {window} {position}"
            );
        }
    }

    #[test]
    fn no_overflow_is_an_empty_track() {
        assert_eq!(bar(3, 3, 3, 0), ["_ ", "_ ", "_ "]);
    }
}
