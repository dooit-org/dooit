//! The workspace and todo panes

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Focus};
use crate::format::{Formatter, TodoColumn, placeholder};
use crate::store::Id;
use crate::theme::{Theme, blend};
use crate::tree::{Node, Row, TreeState};
use crate::ui::dashboard;
use crate::ui::rows::{Cell, layout_row};

/// The pill a pane's title (and its counter) is drawn in
fn label_style(theme: &Theme, focused: bool) -> Style {
    if focused {
        Style::new().fg(theme.background1).bg(theme.primary)
    } else {
        Style::new().fg(theme.foreground1).bg(theme.background3)
    }
}

/// `text` near the bottom-right corner of `area`, like a title on the bottom
/// border: there's no scrollbar, so this says where you are in a long list
pub fn draw_counter(buffer: &mut Buffer, area: Rect, text: &str, style: Style) {
    let text = format!(" {text} ");
    let width = text.width() as u16;
    if area.width >= width + 4 && area.height > 0 {
        buffer.set_string(area.right() - 2 - width, area.bottom() - 1, text, style);
    }
}

pub fn draw_workspaces(frame: &mut Frame, area: Rect, app: &mut App, focused: bool) {
    let rows = app.workspace_rows();
    app.workspace_tree.fix(&rows);
    // a copy to scroll, so the formatters can read the app (and its cursor)
    let mut state = app.workspace_tree.clone();
    let app_ref = &*app;
    let formatter = Formatter::for_app(app_ref);
    let cells = |row: &Row| {
        let description = match (row.node, app_ref.editing.as_ref()) {
            // the raw text: brackets a user typed stay literal
            (node, Some(e)) if e.is_editing(node, TodoColumn::Description) => {
                Line::from(e.input.render())
            }
            (Node::Workspace(id), _) => formatter
                .store
                .workspace(id)
                .map(|w| formatter.workspace_description(w))
                .unwrap_or_default(),
            (Node::Todo(_), _) => Line::default(),
        };
        with_indent(row.depth, vec![Cell::fill(description)])
    };
    draw_tree(
        frame,
        area,
        app_ref,
        ("Workspaces", focused),
        &rows,
        &mut state,
        cells,
    );
    app.workspace_tree = state;
}

/// Nested rows get an extra leading column, 2 wide per level, like Python
fn with_indent(depth: usize, mut cells: Vec<Cell>) -> Vec<Cell> {
    if depth > 0 {
        cells.insert(0, Cell::fixed("", 2 * depth));
    }
    cells
}

/// The right pane: the highlighted workspace's todos, or the dashboard
pub fn draw_right(frame: &mut Frame, area: Rect, app: &mut App) {
    match app.current_workspace() {
        Some(workspace) => draw_todos(frame, area, app, workspace),
        None => dashboard::draw(frame, area, app),
    }
}

fn draw_todos(frame: &mut Frame, area: Rect, app: &mut App, workspace: Id) {
    let rows = app.todo_rows();
    let state = app.todo_trees.entry(workspace).or_default();
    state.fix(&rows);
    // a copy to scroll, so the formatters can read the app (and its cursor)
    let mut state = state.clone();
    let app_ref = &*app;
    let formatter = Formatter::for_app(app_ref);
    // the edited cell shows the raw text: brackets a user typed stay literal
    let cell = |row: &Row, column| {
        let todo = formatter.store.todo(row.node.id())?;
        Some(match app_ref.editing.as_ref() {
            Some(e) if e.is_editing(row.node, column) => Line::from(e.input.render()),
            _ => formatter.todo_cell(todo, column),
        })
    };
    // every column but the description is as wide as its widest value; the
    // status gets a space more, as in Python dooit (`o  Buy milk`)
    let layout = &app_ref.todo_layout;
    let widths: Vec<usize> = layout
        .iter()
        .map(|&c| {
            rows.iter()
                .filter_map(|r| cell(r, c))
                .map(|l| l.width())
                .max()
                .unwrap_or(0)
                .max(1)
                + usize::from(c == TodoColumn::Status)
        })
        .collect();
    let cells = |row: &Row| {
        let cells = layout.iter().zip(&widths).filter_map(|(&column, &width)| {
            let line = cell(row, column)?;
            let line = if line.width() == 0 {
                placeholder().centered()
            } else {
                line
            };
            Some(match column {
                TodoColumn::Description => Cell::fill(line),
                _ => Cell::fixed(line, width),
            })
        });
        with_indent(row.depth, cells.collect())
    };
    let focused = app_ref.focus == Focus::Todos;
    draw_tree(
        frame,
        area,
        app_ref,
        ("Todos", focused),
        &rows,
        &mut state,
        cells,
    );
    app.todo_trees.insert(workspace, state);
}

/// Draws a tree pane with its rows, scrolled to show the cursor, and the
/// counter when they don't all fit
fn draw_tree(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    (title, focused): (&str, bool),
    rows: &[Row],
    state: &mut TreeState,
    cells: impl Fn(&Row) -> Vec<Cell>,
) {
    // like the Python `ModelTree`: a border (heavy by default), padding 1,
    // the title on the border when it fits
    let theme = &app.theme;
    let border = Style::new().fg(if focused {
        theme.primary
    } else {
        theme.background3
    });
    let mut block = Block::new()
        .style(Style::new().bg(theme.background1).fg(theme.foreground3))
        .padding(Padding::uniform(1));
    if let Some(set) = app.appearance.border(focused).set() {
        block = block
            .borders(Borders::ALL)
            .border_set(set)
            .border_style(border);
        // cut short with `…` when it doesn't fit (titles are ASCII)
        let room = usize::from(area.width).saturating_sub(6);
        if room > 0 {
            let title = match title.len() > room {
                true => format!("{}…", &title[..room - 1]),
                false => title.to_string(),
            };
            block = block.title(Line::from(vec![
                Span::styled(set.horizontal_top, border),
                Span::styled(format!(" {title} "), label_style(theme, focused)),
            ]));
        }
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if rows.is_empty() {
        let style = Style::new().fg(blend(theme.foreground3, theme.background1, 0.5));
        let y = inner.y + inner.height.saturating_sub(1) / 2;
        let empty = Paragraph::new(Line::styled("No items to display", style)).centered();
        frame.render_widget(
            empty,
            Rect {
                y,
                height: inner.height.min(1),
                ..inner
            },
        );
    } else if inner.width > 0 && inner.height > 0 {
        let rendered: Vec<Vec<Line>> = rows
            .iter()
            .map(|r| layout_row(&cells(r), inner.width as usize))
            .collect();
        let heights: Vec<usize> = rendered.iter().map(Vec::len).collect();
        scroll_into_view(state, rows, &heights, inner.height as usize);

        // focused: `secondary` at 40% and bold, as Textual's option list
        let highlight = if focused {
            Style::new()
                .bg(blend(theme.secondary, theme.background1, 0.4))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().bg(theme.background3)
        };
        // rows a search filtered out
        let dimmed = Style::new().fg(blend(theme.foreground1, theme.background1, 0.5));
        let cursor = state.index(rows);
        let lines = rendered.into_iter().enumerate().skip(state.offset);
        let lines = lines.flat_map(|(index, lines)| {
            let style = match () {
                _ if rows[index].dimmed => dimmed,
                _ if Some(index) == cursor => highlight,
                _ => Style::new(),
            };
            lines.into_iter().map(move |line| line.patch_style(style))
        });
        for (y, line) in (inner.y..inner.bottom()).zip(lines) {
            frame.render_widget(
                line,
                Rect {
                    y,
                    height: 1,
                    ..inner
                },
            );
        }

        if heights.iter().sum::<usize>() > inner.height as usize {
            let position = cursor.map_or("-".into(), |i| (i + 1).to_string());
            let counter = format!("{position}/{}", rows.len());
            draw_counter(
                frame.buffer_mut(),
                area,
                &counter,
                label_style(theme, focused),
            );
        }
    }

    let opacity = app.appearance.opacity(focused);
    if opacity < 1.0 {
        fade(frame.buffer_mut(), area, theme.background1, opacity);
    }
}

/// Fades everything in `area` toward `background`, like Textual's `opacity`
/// (dooit's `unfocused_opacity`): colours keep `opacity` of themselves
pub fn fade(buffer: &mut Buffer, area: Rect, background: Color, opacity: f32) {
    for position in area.positions() {
        let cell = &mut buffer[position];
        cell.fg = blend(cell.fg, background, opacity);
        cell.bg = blend(cell.bg, background, opacity);
    }
}

/// Like `TreeState::scroll_into_view`, for rows taking several lines
fn scroll_into_view(state: &mut TreeState, rows: &[Row], heights: &[usize], height: usize) {
    state.offset = state.offset.min(rows.len().saturating_sub(1));
    let Some(cursor) = state.index(rows) else {
        return;
    };
    state.offset = state.offset.min(cursor);
    while state.offset < cursor && heights[state.offset..=cursor].iter().sum::<usize>() > height {
        state.offset += 1;
    }
}
