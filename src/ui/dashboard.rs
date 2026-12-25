//! The dashboard: what the right pane shows while no workspace is highlighted

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Paragraph};

use crate::theme::{TEXTUAL_FOREGROUND, Theme};
use crate::ui::pane::centred;

/// Draws the lines centred both ways inside a heavy `background3` border
///
/// Like the Python `Dashboard`: no title, no padding, text in Textual's default
/// foreground. When there's an odd number of spare rows or columns, the extra
/// one goes below or to the right.
pub fn draw(frame: &mut Frame, area: Rect, theme: &Theme, lines: &[String]) {
    let block = Block::bordered()
        .border_type(BorderType::Thick)
        .border_style(Style::new().fg(theme.background3))
        .style(Style::new().bg(theme.background1).fg(TEXTUAL_FOREGROUND));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let height = lines.len().min(inner.height as usize) as u16;
    let top = inner.y + (inner.height - height) / 2;
    for (i, line) in lines.iter().take(height as usize).enumerate() {
        let line = Line::from(line.clone());
        let row = centred(
            Rect::new(inner.x, top + i as u16, inner.width, 1),
            line.width(),
        );
        frame.render_widget(Paragraph::new(line), row);
    }
}
