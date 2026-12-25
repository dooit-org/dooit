//! The workspace and todo panes

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Padding, Paragraph};

use chrono::NaiveDateTime;

use crate::app::{App, Focus};
use crate::format::{TodoColumn, placeholder, todo_cell, todo_cell_width};
use crate::store::{Id, Store};
use crate::theme::{DIM_FACTOR, TEXTUAL_FOREGROUND, Theme, blend};
use crate::tree::{Node, Row, TreeState};
use crate::ui::dashboard;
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

/// The right pane: the highlighted workspace's todos, or the dashboard
pub fn draw_right(frame: &mut Frame, area: Rect, app: &mut App) {
    match app.current_workspace() {
        Some(workspace) => {
            let focused = app.focus == Focus::Todos;
            draw_todos(frame, area, app, workspace, focused);
        }
        None => dashboard::draw(frame, area, &app.theme, &app.dashboard),
    }
}

pub fn draw_todos(frame: &mut Frame, area: Rect, app: &mut App, workspace: Id, focused: bool) {
    let rows = app.todo_rows();
    let now = app.now();
    let state = app.todo_trees.entry(workspace).or_default();
    state.fix(&rows);

    let columns = TodoColumns::new(&app.store, &app.theme, &app.todo_layout, &rows, now);
    let cells = |row: &Row| columns.cells(row);
    draw_tree(
        frame, area, &app.theme, "Todos", focused, &rows, state, cells,
    );
}

/// The todo pane's columns, sized for the rows being shown
struct TodoColumns<'a> {
    store: &'a Store,
    theme: &'a Theme,
    layout: &'a [TodoColumn],
    /// Width of each fixed column, by layout position
    widths: Vec<usize>,
    now: NaiveDateTime,
}

impl<'a> TodoColumns<'a> {
    fn new(
        store: &'a Store,
        theme: &'a Theme,
        layout: &'a [TodoColumn],
        rows: &[Row],
        now: NaiveDateTime,
    ) -> Self {
        // Every column but the description is as wide as its widest value
        let widths = layout
            .iter()
            .map(|&column| {
                rows.iter()
                    .filter_map(|row| store.todo(row.node.id()))
                    .map(|todo| todo_cell_width(theme, todo, column, now))
                    .max()
                    .unwrap_or(1)
            })
            .collect();
        TodoColumns {
            store,
            theme,
            layout,
            widths,
            now,
        }
    }

    fn cells(&self, row: &Row) -> Vec<Cell> {
        let Some(todo) = self.store.todo(row.node.id()) else {
            return Vec::new();
        };
        let cells = self
            .layout
            .iter()
            .zip(&self.widths)
            .map(|(&column, &width)| {
                let line = todo_cell(self.theme, todo, column, self.now);
                let empty = line.width() == 0;
                let line = if empty { placeholder() } else { line };
                let cell = match column {
                    TodoColumn::Description => Cell::fill(line),
                    _ => Cell::fixed(line, width),
                };
                if empty {
                    cell.aligned(Alignment::Center)
                } else {
                    cell
                }
            })
            .collect();
        with_indent(row.depth, cells)
    }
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

    // Textual's option list makes the focused highlight bold, and gives the
    // unfocused one its own default foreground
    let highlight = if focused {
        Style::new()
            .bg(blend(theme.secondary, theme.background1, 0.4))
            .fg(theme.foreground3)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().bg(theme.background3).fg(TEXTUAL_FOREGROUND)
    };
    let cursor = state.index(rows);

    let mut y = inner.y;
    'rows: for (index, lines) in rendered.iter().enumerate().skip(state.offset) {
        for line in lines {
            if y >= inner.bottom() {
                break 'rows;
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

    resolve_dim(frame.buffer_mut(), inner, theme.background1);
}

/// Turns the dim attribute into a colour, the way Textual draws it
///
/// Done once the rows are drawn, since dim text takes the colour of the row
/// it's on (a highlighted row's text colour differs), but always fades towards
/// `background1`, as in the Python version.
pub fn resolve_dim(buffer: &mut Buffer, area: Rect, background: Color) {
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            if cell.modifier.contains(Modifier::DIM) {
                cell.fg = blend(cell.fg, background, DIM_FACTOR);
                cell.modifier.remove(Modifier::DIM);
            }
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
    let line = Line::styled("No items to display", style);
    let row = centred(Rect::new(area.x, y, area.width, 1), line.width());
    frame.render_widget(Paragraph::new(line), row);
}

/// The part of `area` a line `width` wide takes when centred, as Textual
/// centres: the odd spare column goes on the right
///
/// Ratatui's own centring puts it on the left.
pub fn centred(area: Rect, width: usize) -> Rect {
    let left = area.width.saturating_sub(width as u16) / 2;
    Rect::new(area.x + left, area.y, area.width - left, area.height)
}
