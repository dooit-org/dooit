//! Drawing the dashboard: what the right pane shows while no workspace is
//! highlighted
//!
//! Like the Python `Dashboard`: a border (`[appearance] border`, in
//! `background3`), no title, no padding, the whole thing centred vertically
//! (top-aligned and cut at the bottom when it's too tall). Each entry is a
//! block whose lines share a left edge (see `crate::dashboard`); `align`
//! places each block across the pane, cutting what doesn't fit. A
//! `dooit.dashboard` function in `config.lua` gives the entries instead of
//! `[dashboard] lines` (`lua::drawing::dashboard`), laid out the same way.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders};

use crate::app::App;
use crate::dashboard::{Align, Entry};
use crate::theme::Theme;
use crate::ui::wrap::wrap;

pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let mut block = Block::new().style(Style::new().bg(theme.background1).fg(theme.foreground3));
    if let Some(set) = app.appearance.border.set() {
        block = block
            .borders(Borders::ALL)
            .border_set(set)
            .border_style(Style::new().fg(theme.background3));
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // config.lua's dashboard, re-run on every draw, or else `[dashboard]`
    let entries = crate::lua::drawing::dashboard(app)
        .unwrap_or_else(|| app.dashboard.entries(&app.store, app.now()));
    let lines = layout(&entries, theme, inner.width as usize, app.dashboard.align);
    let top = inner.y + inner.height.saturating_sub(lines.len() as u16) / 2;
    for (y, line) in (top..inner.bottom()).zip(lines) {
        frame.render_widget(
            line,
            Rect {
                y,
                height: 1,
                ..inner
            },
        );
    }
}

/// Every line to draw in a pane `width` wide, aligned
///
/// A single-line entry wraps; a multi-line one never does. Either way its
/// lines are padded to the widest, so the block aligns as one piece.
pub fn layout(entries: &[Entry], theme: &Theme, width: usize, align: Align) -> Vec<Line<'static>> {
    let mut placed = Vec::new();
    for entry in entries {
        let lines: Vec<Line<'static>> = entry
            .lines
            .iter()
            .flat_map(|l| match entry.keep_shape {
                true => vec![l.line(theme)],
                false => wrap(&l.line(theme), width),
            })
            .collect();
        let block_width = lines.iter().map(Line::width).max().unwrap_or(0);
        placed.extend(lines.into_iter().map(|mut line| {
            line.spans
                .push(Span::raw(" ".repeat(block_width - line.width())));
            line.alignment(align.into())
        }));
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markup::Markup;
    use ratatui::buffer::Buffer;
    use ratatui::widgets::Widget;

    /// The entries drawn `width` wide, one string per line
    fn drawn(text: &str, width: u16, align: Align) -> Vec<String> {
        let entries = [Entry::new(&Markup::parse(text))];
        let lines = layout(&entries, &Theme::nord(), width.into(), align);
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, lines.len() as u16));
        for (y, line) in lines.into_iter().enumerate() {
            line.render(Rect::new(0, y as u16, width, 1), &mut buffer);
        }
        (0..buffer.area.height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }

    #[test]
    fn a_long_line_wraps_into_a_block_with_one_left_edge() {
        let text = "If you're stuck, press '?' for help.";
        assert_eq!(
            drawn(text, 18, Align::Center),
            [
                " If you're stuck, ",
                " press '?' for    ",
                " help.            "
            ]
        );
        assert_eq!(drawn(text, 18, Align::Right)[2], "  help.           ");
    }

    #[test]
    fn art_keeps_its_shape_and_is_cut_rather_than_wrapped() {
        let art = " /\\  \n/__\\";
        assert_eq!(
            drawn(art, 11, Align::Center),
            ["    /\\     ", "   /__\\    "]
        );
        assert_eq!(
            drawn(art, 11, Align::Right),
            ["       /\\  ", "      /__\\ "]
        );
        assert_eq!(drawn(art, 3, Align::Center), ["/\\ ", "__\\"]);
    }
}
