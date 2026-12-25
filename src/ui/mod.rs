//! Drawing the screen

pub mod bar;
pub mod dashboard;
pub mod pane;
pub mod rows;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::Block;

use crate::app::{App, Focus};

/// Draws the whole screen
pub fn draw(frame: &mut Frame, app: &mut App) {
    let theme = app.theme.clone();
    frame.render_widget(
        Block::new().style(Style::new().bg(theme.background1).fg(theme.foreground3)),
        frame.area(),
    );

    let [main, bar_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());
    let [left, right] = panes_layout(main);

    pane::draw_workspaces(frame, left, app, app.focus == Focus::Workspaces);
    pane::draw_right(frame, right, app);
    bar::draw(frame, bar_area, app);
}

/// The workspace pane takes 2/10 of the width, the todo pane the rest
pub fn panes_layout(area: Rect) -> [Rect; 2] {
    Layout::horizontal([Constraint::Ratio(2, 10), Constraint::Ratio(8, 10)]).areas(area)
}
