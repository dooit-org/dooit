//! The workspace and todo panes

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph};

use crate::app::{App, Focus};
use crate::appearance::Appearance;
use crate::edit::Editing;
use crate::format::{Formatter, TodoColumn, placeholder};
use crate::store::Id;
use crate::theme::{DIM_FACTOR, TEXTUAL_FOREGROUND, Theme, blend};
use crate::tree::{Node, Row, TreeState};
use crate::ui::dashboard;
use crate::ui::rows::{Cell, layout_row};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// A bordered pane like the Python `ModelTree`: a border (heavy by default),
/// padding 1, a title on the border
///
/// An unfocused pane's border colour is faded once here and once more with
/// the rest of the pane (`fade`): Textual fades a widget's border twice.
pub fn pane_block(
    theme: &Theme,
    appearance: &Appearance,
    title: Option<&str>,
    focused: bool,
) -> Block<'static> {
    let border = if focused {
        theme.primary
    } else {
        theme.background3
    };
    let title_style = label_style(theme, focused);
    let opacity = appearance.opacity(focused);
    let border = Style::new().fg(blend(border, theme.background1, opacity));

    let mut block = Block::new()
        .style(Style::new().bg(theme.background1).fg(theme.foreground3))
        .padding(Padding::uniform(1));
    let Some(set) = appearance.border(focused).set() else {
        return block;
    };
    block = block
        .borders(Borders::ALL)
        .border_set(set)
        .border_style(border);

    if let Some(title) = title {
        block = block.title(Line::from(vec![
            Span::styled(set.horizontal_top, border),
            Span::styled(format!(" {title} "), title_style),
        ]));
    }
    block
}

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
    {
        let app = &*app;
        let formatter = Formatter::for_app(app);
        let editing = app.editing.as_ref();
        let cells = |row: &Row| workspace_cells(&formatter, row, editing);
        draw_tree(
            frame,
            area,
            &app.theme,
            &app.appearance,
            "Workspaces",
            focused,
            &rows,
            &mut state,
            cells,
        );
    }
    app.workspace_tree = state;
}

fn workspace_cells(formatter: &Formatter, row: &Row, editing: Option<&Editing>) -> Vec<Cell> {
    let description = match (row.node, editing) {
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
        None => dashboard::draw(frame, area, app),
    }
}

pub fn draw_todos(frame: &mut Frame, area: Rect, app: &mut App, workspace: Id, focused: bool) {
    let rows = app.todo_rows();
    let state = app.todo_trees.entry(workspace).or_default();
    state.fix(&rows);

    // a copy to scroll, so the formatters can read the app (and its cursor)
    let mut state = state.clone();
    {
        let app = &*app;
        let columns = TodoColumns {
            formatter: Formatter::for_app(app),
            layout: &app.todo_layout,
            editing: app.editing.as_ref(),
            widths: Vec::new(),
        }
        .sized_for(&rows);
        let cells = |row: &Row| columns.cells(row);
        draw_tree(
            frame,
            area,
            &app.theme,
            &app.appearance,
            "Todos",
            focused,
            &rows,
            &mut state,
            cells,
        );
    }
    app.todo_trees.insert(workspace, state);
}

/// The todo pane's columns, sized for the rows being shown
struct TodoColumns<'a> {
    formatter: Formatter<'a>,
    layout: &'a [TodoColumn],
    /// The edit in progress, drawn in place of its cell
    editing: Option<&'a Editing>,
    /// Width of each fixed column, by layout position
    widths: Vec<usize>,
}

impl TodoColumns<'_> {
    /// The edited cell, if `row`'s `column` is being edited
    fn editor(&self, row: &Row, column: TodoColumn) -> Option<&Editing> {
        self.editing.filter(|e| e.is_editing(row.node, column))
    }

    /// Every column but the description is as wide as its widest value
    fn sized_for(mut self, rows: &[Row]) -> Self {
        self.widths = self
            .layout
            .iter()
            .map(|&column| {
                rows.iter()
                    .filter_map(|row| {
                        let todo = self.formatter.store.todo(row.node.id())?;
                        // Python grows the column with the text being typed
                        Some(match self.editor(row, column) {
                            Some(e) => {
                                let shown = self.formatter.todo_cell(todo, column).width();
                                shown.max(1).max(e.input.len() + 1)
                            }
                            None => self.formatter.todo_cell_width(todo, column),
                        })
                    })
                    .max()
                    .unwrap_or(1)
            })
            .collect();
        self
    }

    fn cells(&self, row: &Row) -> Vec<Cell> {
        let Some(todo) = self.formatter.store.todo(row.node.id()) else {
            return Vec::new();
        };
        let cells = self
            .layout
            .iter()
            .zip(&self.widths)
            .map(|(&column, &width)| {
                if let Some(editing) = self.editor(row, column) {
                    // the raw text: brackets a user typed stay literal
                    let line = Line::from(editing.input.render());
                    return match column {
                        TodoColumn::Description => Cell::fill(line),
                        _ => Cell::fixed(line, width),
                    };
                }
                let line = self.formatter.todo_cell(todo, column);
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
    appearance: &Appearance,
    title: &str,
    focused: bool,
    rows: &[Row],
    state: &mut TreeState,
    cells: impl Fn(&Row) -> Vec<Cell>,
) {
    let title = border_label(title, area.width);
    let block = pane_block(theme, appearance, title.as_deref(), focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let opacity = appearance.opacity(focused);
    if inner.width > 0 && inner.height > 0 {
        if rows.is_empty() {
            draw_empty(frame, inner, theme);
        } else if draw_rows(frame, inner, theme, (focused, opacity), rows, state, cells) {
            let position = state
                .index(rows)
                .map_or("-".into(), |i| (i + 1).to_string());
            let counter = format!("{position}/{}", rows.len());
            draw_counter(
                frame.buffer_mut(),
                area,
                &counter,
                label_style(theme, focused),
            );
        }
    }

    // Textual fades the pane first, then turns dim text into colour
    if opacity < 1.0 {
        fade(frame.buffer_mut(), area, theme.background1, opacity);
    }
    resolve_dim(frame.buffer_mut(), inner, theme.background1);
}

/// The rows of a tree pane, scrolled to show the cursor; true when they
/// don't all fit
fn draw_rows(
    frame: &mut Frame,
    inner: Rect,
    theme: &Theme,
    (focused, opacity): (bool, f32),
    rows: &[Row],
    state: &mut TreeState,
    cells: impl Fn(&Row) -> Vec<Cell>,
) -> bool {
    let height = inner.height as usize;
    let rendered: Vec<Vec<Line<'static>>> = rows
        .iter()
        .map(|r| layout_row(&cells(r), inner.width as usize))
        .collect();
    let heights: Vec<usize> = rendered.iter().map(Vec::len).collect();
    scroll_into_view(state, rows, &heights, height);

    // Textual's option list makes the focused highlight bold, and gives the
    // unfocused one its own default foreground
    let highlight = if focused {
        Style::new()
            .bg(blend(theme.secondary, theme.background1, 0.4))
            .fg(theme.foreground3)
            .add_modifier(Modifier::BOLD)
    } else {
        // faded twice in a faded pane, like the border (see `pane_block`)
        let background = blend(theme.background3, theme.background1, opacity);
        Style::new().bg(background).fg(TEXTUAL_FOREGROUND)
    };
    // rows a search filtered out; Textual draws a disabled option this way
    // even when it's highlighted
    let dimmed = Style::new().fg(blend(theme.foreground1, theme.background1, 0.5));
    let cursor = state.index(rows);

    let mut y = inner.y;
    'rows: for (index, lines) in rendered.iter().enumerate().skip(state.offset) {
        for line in lines {
            if y >= inner.bottom() {
                break 'rows;
            }
            let area = Rect::new(inner.x, y, inner.width, 1);
            let mut paragraph = Paragraph::new(line.clone());
            if rows[index].dimmed {
                paragraph = paragraph.style(dimmed);
            } else if Some(index) == cursor {
                paragraph = paragraph.style(highlight);
            }
            frame.render_widget(paragraph, area);
            y += 1;
        }
    }

    heights.iter().sum::<usize>() > height
}

/// A border title cut to fit a box `width` wide, as Textual cuts it
///
/// Textual keeps a corner and a border cell plus a space on each side, so the
/// text gets `width - 6` cells and ends with `…` when it's longer (`Works…`);
/// with no room at all there's no title.
pub fn border_label(text: &str, width: u16) -> Option<String> {
    let room = (width as usize).saturating_sub(6);
    if text.is_empty() || room == 0 {
        return None;
    }
    Some(if text.width() > room {
        ellipsize(text, room)
    } else {
        text.to_string()
    })
}

/// `text` cut to `width` cells, its last cell replaced by `…`
pub fn ellipsize(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > width.saturating_sub(1) {
            break;
        }
        used += w;
        out.push(c);
    }
    out.extend(std::iter::repeat_n(' ', width.saturating_sub(1) - used));
    out.push('…');
    out
}

/// Fades everything in `area` toward `background`, like Textual's `opacity`
/// (dooit's `unfocused_opacity`): colours keep `opacity` of themselves
pub fn fade(buffer: &mut Buffer, area: Rect, background: Color, opacity: f32) {
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            cell.fg = blend(cell.fg, background, opacity);
            cell.bg = blend(cell.bg, background, opacity);
        }
    }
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
