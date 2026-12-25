//! The notice: a message box over the panes until a key is pressed
//!
//! Used for the "Problems in config.toml" list at startup. It's sized to its
//! text (within the screen), each message a bullet whose wrapped lines hang
//! under it, in a heavy `yellow` (warning) border with the title on `yellow`,
//! like a warning toast.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::notify::Notice;
use crate::theme::Theme;
use crate::ui::wrap::{Overflow, wrap};

/// The box's width when the messages are short
const MIN_WIDTH: u16 = 40;
/// Borders and padding on each side
const FRAME: u16 = 4;
const BULLET: &str = "• ";
const HINT: &str = " Press any key to continue ";

pub fn draw(frame: &mut Frame, area: Rect, theme: &Theme, notice: &Notice) {
    let title = format!(" {} ", notice.title);
    let longest = notice
        .messages
        .iter()
        .map(|m| m.width() + BULLET.width())
        .chain([title.width() + 3, HINT.width() + 3])
        .max()
        .unwrap_or(0) as u16;
    let width = (longest + FRAME)
        .max(MIN_WIDTH)
        .min(area.width.saturating_sub(4))
        .max(area.width.min(FRAME + 8));
    let text_width = width.saturating_sub(FRAME) as usize;

    let mut lines = message_lines(&notice.messages, text_width);
    let max_lines = area.height.saturating_sub(2 + 2) as usize;
    if lines.len() > max_lines {
        lines.truncate(max_lines.saturating_sub(1));
        lines.push(Line::from("…"));
    }

    let height = (lines.len() as u16 + 2 + 2).min(area.height);
    let x = area.x + (area.width - width) / 2;
    let y = area.y + (area.height - height) / 2;
    let rect = Rect::new(x, y, width, height);

    let border = Style::new().fg(theme.yellow);
    let block = Block::bordered()
        .border_type(BorderType::Thick)
        .border_style(border)
        .title(Line::from(vec![
            Span::styled("━", border),
            Span::styled(
                title,
                Style::new()
                    .fg(theme.background1)
                    .bg(theme.yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]))
        .title_bottom(
            Line::from(vec![
                Span::styled(HINT, Style::new().fg(theme.foreground1)),
                Span::styled("━", border),
            ])
            .right_aligned(),
        )
        .padding(Padding::uniform(1))
        .style(Style::new().bg(theme.background2).fg(theme.foreground3));
    frame.render_widget(Clear, rect);
    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

/// Each message as a bullet, wrapped to `width` with its lines hanging
/// under the first
fn message_lines(messages: &[String], width: usize) -> Vec<Line<'static>> {
    let indent = BULLET.width();
    let mut lines = Vec::new();
    for message in messages {
        let wrapped = wrap(
            &Line::from(message.clone()),
            width.saturating_sub(indent).max(1),
            Overflow::Fold,
        );
        for (i, line) in wrapped.into_iter().enumerate() {
            let lead = if i == 0 { BULLET } else { "  " };
            let mut spans = vec![Span::raw(lead)];
            spans.extend(line.spans);
            lines.push(Line::from(spans));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.to_string()).collect()
    }

    #[test]
    fn long_messages_hang_under_their_bullet() {
        let lines = message_lines(&["short".into(), "a message that is too long".into()], 14);
        assert_eq!(
            text(&lines),
            ["• short", "• a message ", "  that is too ", "  long"]
        );
    }
}
