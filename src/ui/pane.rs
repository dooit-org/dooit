//! The workspace and todo panes

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Padding, Paragraph};

use crate::app::App;
use crate::store::Store;
use crate::theme::{Theme, blend};
use crate::tree::{Node, Row, TreeState};
use crate::ui::rows::{Cell, layout_row};

/// A bordered pane like the Python `ModelTree`: heavy border, padding 1, a title
pub fn pane_block(theme: &Theme, title: Option<&str>, focused: bool) -> Block<'static> {
    let (border, title_style) = if focused {
        (
            Style::new().fg(theme.primary),
            Style::new().fg(theme.background1).bg(theme.primary),
        )
    } else {
        (
            Style::new().fg(theme.background3),
            Style::new().fg(theme.foreground1).bg(theme.background3),
        )
    };

    let mut block = Block::bordered()
        .border_type(BorderType::Thick)
        .border_style(border)
        .style(Style::new().bg(theme.background1).fg(theme.foreground3))
        .padding(Padding::uniform(1));

    if let Some(title) = title {
        block = block.title(Line::from(vec![
            Span::styled("━", border),
            Span::styled(format!(" {title} "), title_style),
        ]));
    }
    block
}

pub fn draw_workspaces(frame: &mut Frame, area: Rect, app: &mut App, focused: bool) {
    let rows = app.workspace_rows();
    app.workspace_tree.fix(&rows);

    let store = &app.store;
    let cells = |row: &Row| workspace_cells(store, row);
    draw_tree(
        frame,
        area,
        &app.theme,
        "Workspaces",
        focused,
        &rows,
        &mut app.workspace_tree,
        cells,
    );
}

fn workspace_cells(store: &Store, row: &Row) -> Vec<Cell> {
    let description = match row.node {
        Node::Workspace(id) => store
            .workspace(id)
            .map(|w| w.description.clone())
            .unwrap_or_default(),
        Node::Todo(_) => String::new(),
    };
    with_indent(row.depth, vec![Cell::fill(description)])
}

/// Nested rows get an extra leading column, 2 wide per level, like Python
pub fn with_indent(depth: usize, mut cells: Vec<Cell>) -> Vec<Cell> {
    if depth > 0 {
        cells.insert(0, Cell::fixed("", 2 * depth));
    }
    cells
}

/// The right pane: the dashboard until a workspace is highlighted
pub fn draw_right(frame: &mut Frame, area: Rect, app: &mut App) {
    let block = pane_block(&app.theme, None, false).padding(Padding::ZERO);
    frame.render_widget(block, area);
}

/// Draws a tree pane with its rows
#[allow(clippy::too_many_arguments)]
pub fn draw_tree(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    title: &str,
    focused: bool,
    rows: &[Row],
    state: &mut TreeState,
    cells: impl Fn(&Row) -> Vec<Cell>,
) {
    let block = pane_block(theme, Some(title), focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if rows.is_empty() {
        draw_empty(frame, inner, theme);
        return;
    }

    let width = inner.width as usize;
    let rendered: Vec<Vec<Line<'static>>> =
        rows.iter().map(|r| layout_row(&cells(r), width)).collect();
    let heights: Vec<usize> = rendered.iter().map(Vec::len).collect();
    scroll_into_view(state, rows, &heights, inner.height as usize);

    let highlight = if focused {
        Style::new()
            .bg(blend(theme.secondary, theme.background1, 0.4))
            .fg(theme.foreground3)
    } else {
        Style::new().bg(theme.background3)
    };
    let cursor = state.index(rows);

    let mut y = inner.y;
    for (index, lines) in rendered.iter().enumerate().skip(state.offset) {
        for line in lines {
            if y >= inner.bottom() {
                return;
            }
            let area = Rect::new(inner.x, y, inner.width, 1);
            let mut paragraph = Paragraph::new(line.clone());
            if Some(index) == cursor {
                paragraph = paragraph.style(highlight);
            }
            frame.render_widget(paragraph, area);
            y += 1;
        }
    }
}

/// Like `TreeState::scroll_into_view`, for rows taking several lines
fn scroll_into_view(state: &mut TreeState, rows: &[Row], heights: &[usize], height: usize) {
    state.offset = state.offset.min(rows.len().saturating_sub(1));
    let Some(cursor) = state.index(rows) else {
        return;
    };
    if cursor < state.offset {
        state.offset = cursor;
    }
    while state.offset < cursor && heights[state.offset..=cursor].iter().sum::<usize>() > height {
        state.offset += 1;
    }
}

fn draw_empty(frame: &mut Frame, area: Rect, theme: &Theme) {
    let style = Style::new().fg(blend(theme.foreground3, theme.background1, 0.5));
    let y = area.y + area.height.saturating_sub(1) / 2;
    frame.render_widget(
        Paragraph::new("No items to display")
            .style(style)
            .alignment(Alignment::Center),
        Rect::new(area.x, y, area.width, 1),
    );
}
