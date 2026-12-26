//! Drawing the screen

pub mod bar;
pub mod dashboard;
pub mod help;
pub mod notice;
pub mod pane;
pub mod wrap;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Block;

use crate::app::{App, Focus};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Draws the whole screen
pub fn draw(frame: &mut Frame, app: &mut App) {
    // the help screen covers everything, the bar included, as in Python
    if app.help.is_some() {
        help::draw(frame, frame.area(), app);
    } else {
        draw_main(frame, app);
    }
    if let Some(notice) = &app.notice {
        notice::draw(frame, frame.area(), &app.theme, notice);
    }
    undim(frame.buffer_mut());
}

/// `dim` as a colour halfway to the background, like Textual: many
/// terminals ignore the faint attribute on true colours
fn undim(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if cell.modifier.contains(Modifier::DIM) {
            cell.modifier.remove(Modifier::DIM);
            cell.fg = crate::theme::blend(cell.fg, cell.bg, 0.5);
        }
    }
}

/// The panes and the bar
fn draw_main(frame: &mut Frame, app: &mut App) {
    let theme = app.theme.clone();
    frame.render_widget(
        Block::new().style(Style::new().bg(theme.background1).fg(theme.foreground3)),
        frame.area(),
    );

    let [main, bar_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());
    if app.workspaces_hidden {
        pane::draw_right(frame, main, app);
    } else {
        let [left, right] = panes_layout(main);
        pane::draw_workspaces(frame, left, app, app.focus == Focus::Workspaces);
        pane::draw_right(frame, right, app);
    }
    bar::draw(frame, bar_area, app);
}

/// The workspace pane takes 2/10 of the width, the todo pane the rest
///
/// Rounded down, as Textual places `2fr 8fr` (ratatui's ratios round to
/// nearest, which made the left pane a column wider at some widths).
pub fn panes_layout(area: Rect) -> [Rect; 2] {
    let left = area.width / 5;
    Layout::horizontal([Constraint::Length(left), Constraint::Min(0)]).areas(area)
}

/// `text` cut short with `…` to fit `width` columns
pub fn ellipsis(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    let mut used = 1;
    let fits = |c: &char| {
        used += c.width().unwrap_or(0);
        used <= width
    };
    text.chars().take_while(fits).collect::<String>() + "…"
}
