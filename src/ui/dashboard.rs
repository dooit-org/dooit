//! Drawing the dashboard: what the right pane shows while no workspace is
//! highlighted
//!
//! Like the Python `Dashboard`: a border (`[appearance] border`, in
//! `background3`), no title, no padding, text in Textual's default foreground,
//! the whole thing centred vertically (top-aligned and cut at the bottom when
//! it's too tall). Each entry is a block whose lines share a left edge (see
//! `crate::dashboard`); `align` places each block across the pane. A
//! `dooit.dashboard` function in `config.lua` gives the entries instead of
//! `[dashboard] lines` (`lua::drawing::dashboard`), laid out the same way.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Block;
use unicode_width::UnicodeWidthChar;

use crate::app::App;
use crate::dashboard::{Align, Entry};
use crate::theme::{TEXTUAL_FOREGROUND, Theme};
use crate::ui::pane::resolve_dim;
use crate::ui::wrap::wrap_content;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let mut block = Block::new().style(Style::new().bg(theme.background1).fg(TEXTUAL_FOREGROUND));
    if let Some(set) = app.appearance.border.set() {
        block = block
            .borders(ratatui::widgets::Borders::ALL)
            .border_set(set)
            .border_style(Style::new().fg(theme.background3));
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    // config.lua's dashboard, re-run on every draw, or else `[dashboard]`
    let entries = crate::lua::drawing::dashboard(app)
        .unwrap_or_else(|| app.dashboard.entries(&app.store, app.now()));
    let lines = layout(&entries, theme, inner.width as usize, app.dashboard.align);
    let spare = (inner.height as usize).saturating_sub(lines.len());
    let top = inner.y + (spare / 2) as u16;
    let buffer = frame.buffer_mut();
    for (i, (x, line)) in lines.iter().enumerate() {
        let y = top + i as u16;
        if y >= inner.bottom() {
            break;
        }
        draw_line(buffer, inner, y, *x, line);
    }
    resolve_dim(buffer, inner, theme.background1);
}

/// Every line to draw, with the column it starts at (negative: cut on the
/// left), for a pane `width` wide
///
/// A single-line entry wraps like Textual's `Static` (lines broken mid-text
/// lose trailing spaces); a multi-line one never wraps. Either way the
/// block's width is its widest line, trailing spaces included.
pub fn layout(
    entries: &[Entry],
    theme: &Theme,
    width: usize,
    align: Align,
) -> Vec<(i32, Line<'static>)> {
    let mut placed = Vec::new();
    for entry in entries {
        let lines: Vec<Line<'static>> = if entry.keep_shape {
            entry.lines.iter().map(|l| l.line(theme)).collect()
        } else {
            entry
                .lines
                .iter()
                .flat_map(|l| wrap_content(&l.line(theme), width))
                .collect()
        };
        let block_width = lines.iter().map(Line::width).max().unwrap_or(0);
        let x = align.offset(width, block_width);
        placed.extend(lines.into_iter().map(|line| (x, line)));
    }
    placed
}

/// Draws `line` on row `y` of `area` from column `x` (relative to `area`),
/// cutting whatever falls outside
fn draw_line(buffer: &mut Buffer, area: Rect, y: u16, x: i32, line: &Line<'static>) {
    let line = if x < 0 {
        skip_cells(line, (-x) as usize)
    } else {
        line.clone()
    };
    let x = x.max(0) as u16;
    if x >= area.width {
        return;
    }
    buffer.set_line(area.x + x, y, &line, area.width - x);
}

/// `line` without its first `n` cells; a wide character cut in half
/// becomes a space
fn skip_cells(line: &Line<'static>, n: usize) -> Line<'static> {
    let mut skipped = 0;
    let mut spans = Vec::new();
    for span in &line.spans {
        let mut text = String::new();
        for c in span.content.chars() {
            let w = c.width().unwrap_or(0);
            if skipped >= n {
                text.push(c);
            } else {
                skipped += w;
                if skipped > n {
                    text.push_str(&" ".repeat(skipped - n));
                }
            }
        }
        if !text.is_empty() {
            spans.push(Span::styled(text, span.style));
        }
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markup::Markup;

    fn entry(text: &str) -> Entry {
        Entry::new(&Markup::parse(text))
    }

    fn texts(entries: &[Entry], width: usize, align: Align) -> Vec<(i32, String)> {
        layout(entries, &Theme::nord(), width, align)
            .into_iter()
            .map(|(x, l)| (x, l.to_string()))
            .collect()
    }

    #[test]
    fn a_long_line_wraps_into_a_block_with_one_left_edge() {
        let entries = [entry("If you're stuck, press '?' for help.")];
        assert_eq!(
            texts(&entries, 18, Align::Center),
            [
                (1, "If you're stuck,".into()),
                (1, "press '?' for".into()),
                (1, "help.".into())
            ]
        );
        assert_eq!(texts(&entries, 18, Align::Right)[2], (2, "help.".into()));
    }

    #[test]
    fn art_keeps_its_shape_and_is_cut_rather_than_wrapped() {
        let entries = [entry(" /\\  \n/__\\")];
        for (align, x) in [(Align::Left, 0), (Align::Center, 3), (Align::Right, 6)] {
            assert_eq!(
                texts(&entries, 11, align),
                [(x, " /\\  ".into()), (x, "/__\\".into())]
            );
        }
        assert_eq!(texts(&entries, 3, Align::Center)[1], (-1, "/__\\".into()));
    }

    #[test]
    fn cutting_on_the_left_keeps_styles_and_splits_wide_characters() {
        let line = Markup::parse("ab[red]日c[/]").line(&Theme::nord());
        let cut = skip_cells(&line, 3);
        assert_eq!(cut.to_string(), " c");
        assert_eq!(cut.spans[0].style.fg, Some(Theme::nord().red));
        assert_eq!(skip_cells(&line, 2).to_string(), "日c");
    }
}
