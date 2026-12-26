//! The workspace and todo panes

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, Borders, HighlightSpacing, Padding, Paragraph, Row as TableRow, Table, TableState,
};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Focus};
use crate::format::{Formatter, TodoColumn, placeholder};
use crate::input::Input;
use crate::search;
use crate::store::Id;
use crate::theme::{Theme, blend};
use crate::tree::{Row, TreeState};
use crate::ui::wrap::{hanging, join, styled_chars, wrap};
use crate::ui::{dashboard, ellipsis};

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
    let formatter = Formatter::for_app(app);
    let cells = rows.iter().map(|row| match &app.editing {
        Some(e) if e.is_editing(row.node, TodoColumn::Description) => vec![edited(&e.input)],
        _ => vec![
            (app.store.workspace(row.node.id()))
                .map(|w| formatter.workspace_description(w))
                .unwrap_or_default(),
        ],
    });
    let (pane, tree) = (("Workspaces", focused), (&rows[..], &app.workspace_tree));
    let columns = [TodoColumn::Description];
    app.workspace_tree.offset = draw_tree(frame, area, app, pane, tree, &columns, cells);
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
    app.todo_trees.entry(workspace).or_default().fix(&rows);
    let formatter = Formatter::for_app(app);
    let cells = rows.iter().map(|row| {
        let todo = app.store.todo(row.node.id());
        let cell = |column| match (&app.editing, todo) {
            (Some(e), _) if e.is_editing(row.node, column) => edited(&e.input),
            (_, Some(todo)) => formatter.todo_cell(todo, column),
            (_, None) => Line::default(),
        };
        app.todo_layout.iter().map(|&c| cell(c)).collect()
    });
    let pane = ("Todos", app.focus == Focus::Todos);
    let tree = (&rows[..], &app.todo_trees[&workspace]);
    let offset = draw_tree(frame, area, app, pane, tree, &app.todo_layout, cells);
    app.todo_trees.entry(workspace).or_default().offset = offset;
}

/// Draws a tree pane, scrolled to show the cursor, with the counter when the
/// rows don't all fit; returns the new scroll offset
///
/// `cells` has each row's value per column (an empty line for none). Every
/// column but the description is as wide as its widest value, the status a
/// space more as in Python dooit (`o  Buy milk`); the description takes the
/// rest, wrapping onto more lines. One space at each edge and between
/// columns.
fn draw_tree(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    (title, focused): (&str, bool),
    (rows, state): (&[Row], &TreeState),
    columns: &[TodoColumn],
    cells: impl Iterator<Item = Vec<Line<'static>>>,
) -> usize {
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
        // cut short with `…` when it doesn't fit
        let room = usize::from(area.width).saturating_sub(6);
        if room > 0 {
            let title = ellipsis(title, room);
            block = block.title(Line::from(vec![
                Span::styled(set.horizontal_top, border),
                Span::styled(format!(" {title} "), label_style(theme, focused)),
            ]));
        }
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut offset = state.offset;
    if rows.is_empty() {
        // what to press to add the first one, wrapped in a narrow pane
        let style = Style::new().fg(blend(theme.foreground3, theme.background1, 0.5));
        let add = app.keys.bindings().find(|(_, b)| b.action == "add_sibling");
        let add = add.map_or(String::new(), |(k, _)| format!(": press {k} to add one"));
        let text = format!("No {} yet{add}", title.to_lowercase());
        let lines = wrap(&Line::styled(text, style), inner.width.into());
        let height = (lines.len() as u16).min(inner.height);
        let y = inner.y + (inner.height - height) / 2;
        let area = Rect { y, height, ..inner };
        frame.render_widget(Paragraph::new(lines).centered(), area);
    } else {
        let mut cells: Vec<Vec<Line>> = cells.collect();
        let description = columns.iter().position(|&c| c == TodoColumn::Description);
        // the search's matches stand out in the rows that match
        let found = Style::new().fg(theme.yellow).add_modifier(Modifier::BOLD);
        for (_, cells) in rows.iter().zip(&mut cells).filter(|(r, _)| !r.dimmed) {
            if let Some(cell) = description.and_then(|d| cells.get_mut(d)) {
                *cell = mark_matches(cell, &state.filter, found);
            }
        }
        // the columns up to the description (or the first column) move right
        // with the row's depth, 2 per level and a gap, as in Python dooit;
        // they share one table column, so the others stay lined up
        let d = description.unwrap_or(0);
        let blank = placeholder(&app.formats.empty);
        let indent = |row: &Row| match row.depth {
            0 => 0,
            depth => 2 * depth + 1,
        };
        let mut widths: Vec<usize> = (columns.iter().enumerate())
            .map(|(j, &column)| {
                let widest = rows.iter().zip(&cells).map(|(r, c)| {
                    let indent = if description.is_none() && j == 0 {
                        indent(r)
                    } else {
                        0
                    };
                    indent + c[j].width()
                });
                let widest = widest.max().unwrap_or(0).max(blank.width());
                match column {
                    TodoColumn::Description => 0,
                    TodoColumn::Status => widest + 1,
                    _ => widest,
                }
            })
            .collect();
        // 0 in a very narrow pane: the description doesn't show at all
        let fill = usize::from(inner.width)
            .saturating_sub(widths.iter().sum::<usize>() + columns.len() + 1);
        if let Some(j) = description {
            widths[j] = fill;
        }
        let lead_width: usize = widths[..d].iter().map(|w| w + 1).sum();
        let empty = |line: Line<'static>| match line.width() {
            0 => blank.clone(),
            _ => line,
        };
        let faint = Style::new().fg(theme.background3);
        let texts: Vec<Vec<Text>> = (cells.into_iter().zip(guides(rows)))
            .map(|(cells, (guide, rest))| {
                let mut cells = cells.into_iter();
                let mut lead = vec![Span::styled(guide, faint)];
                for &width in &widths[..d] {
                    let line = empty(cells.next().unwrap_or_default());
                    let gap = width.saturating_sub(line.width()) + 1;
                    lead.extend(line.spans);
                    lead.push(Span::raw(" ".repeat(gap)));
                }
                let first = empty(cells.next().unwrap_or_default());
                let lead = Line::from(lead);
                let indent = lead.width();
                let mut first = hanging(lead, &first, lead_width + widths[d]);
                // the guides go on past the lines a description wraps onto
                if let Some(pad) = indent.checked_sub(rest.width()) {
                    for line in &mut first[1..] {
                        line.spans[0] = Span::raw(" ".repeat(pad));
                        line.spans.insert(0, Span::styled(rest.clone(), faint));
                    }
                }
                let rest = cells
                    .zip(&widths[d + 1..])
                    .map(|(line, &width)| match line.width() {
                        0 => Text::from(blank.clone().centered()),
                        _ => Text::from(hanging(Line::default(), &line, width)),
                    });
                std::iter::once(Text::from(first)).chain(rest).collect()
            })
            .collect();
        let heights: Vec<usize> = (texts.iter())
            .map(|cells| cells.iter().map(Text::height).max().unwrap_or(1))
            .collect();

        // focused: `secondary` at 40% and bold, as Textual's option list;
        // under the cells' own styles, so a cell that isn't bold stays so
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
        let table_rows = (rows.iter().enumerate().zip(texts).zip(&heights)).map(
            |(((i, row), cells), &height)| {
                let style = match () {
                    _ if row.dimmed => dimmed,
                    _ if Some(i) == cursor => highlight,
                    _ => Style::new(),
                };
                TableRow::new(cells).height(height as u16).style(style)
            },
        );
        let widths = std::iter::once(lead_width + widths[d])
            .chain(widths[d + 1..].iter().copied())
            .map(|w| Constraint::Length(w as u16));
        // the left edge is the (always kept) highlight column: an accent bar
        // on the cursor row, in either pane
        let accent = Span::styled("▌", Style::new().fg(theme.primary));
        let table = (Table::new(table_rows, widths).highlight_symbol(accent))
            .highlight_spacing(HighlightSpacing::Always);
        // selected only to scroll to the cursor
        let mut table_state = TableState::new().with_offset(offset).with_selected(cursor);
        frame.render_stateful_widget(table, inner, &mut table_state);
        offset = table_state.offset();
        place_cursor(frame, inner);

        if heights.iter().sum::<usize>() > usize::from(inner.height) {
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
    offset
}

/// Tree guides for each row's indent, on its first line (`│ ├─ `) and on
/// the lines it wraps onto (`│ │ │`, the last joining it to its children)
fn guides(rows: &[Row]) -> Vec<(String, String)> {
    // more[k]: a later row at depth k comes before any shallower one
    let mut more: Vec<bool> = Vec::new();
    let mut guides: Vec<_> = (rows.iter().enumerate().rev())
        .map(|(i, row)| {
            let d = row.depth;
            more.resize(d + 1, false);
            let line = |k: usize| if more[k] { "│ " } else { "  " };
            let ancestors: String = (1..d).map(line).collect();
            let child = rows.get(i + 1).is_some_and(|r| r.depth > d);
            let first = match (d, more[d]) {
                (0, _) => String::new(),
                (_, true) => format!("{ancestors}├─ "),
                (_, false) => format!("{ancestors}└─ "),
            };
            let own = if d > 0 { line(d) } else { "" };
            let rest = format!("{ancestors}{own}{}", if child { '│' } else { ' ' });
            more[d] = true;
            (first, rest)
        })
        .collect();
    guides.reverse();
    guides
}

/// `line` with the query's matches in `style`
fn mark_matches(line: &Line, query: &str, style: Style) -> Line<'static> {
    let mut chars = styled_chars(line);
    let text: String = chars.iter().map(|&(c, _)| c).collect();
    for range in search::ranges(query, &text) {
        chars[range]
            .iter_mut()
            .for_each(|(_, s)| *s = s.patch(style));
    }
    join(&chars)
}

/// Mark the edited cell's cursor (as underline colours, which nothing else
/// sets): the character before it and the one under it carry them, so
/// `place_cursor` finds where wrapping put them on screen
const BEFORE_CURSOR: Color = Color::Rgb(1, 2, 3);
const AT_CURSOR: Color = Color::Rgb(1, 2, 4);

/// The text being edited, raw (brackets a user typed stay literal), with a
/// space for the cursor past the end, and the cursor marked
fn edited(input: &Input) -> Line<'static> {
    let (text, cursor) = input.render();
    let mark = |i: usize| match i {
        _ if i + 1 == cursor => Style::new().underline_color(BEFORE_CURSOR),
        _ if i == cursor => Style::new().underline_color(AT_CURSOR),
        _ => Style::new(),
    };
    let chars = text.chars().chain([' ']).enumerate();
    Line::from_iter(chars.map(|(i, c)| Span::styled(c.to_string(), mark(i))))
}

/// Puts the terminal cursor on the marked character, or after the one before
/// it when a line break dropped it (a space); clears the marks
fn place_cursor(frame: &mut Frame, area: Rect) {
    let (mut at, mut after) = (None, None);
    let buffer = frame.buffer_mut();
    for p in area.positions() {
        let cell = &mut buffer[p];
        match cell.underline_color {
            AT_CURSOR => drop(at.get_or_insert(p)),
            BEFORE_CURSOR => after = Some(Position::new(p.x + cell.symbol().width() as u16, p.y)),
            _ => continue,
        }
        cell.underline_color = Color::Reset;
    }
    if let Some(position) = at.or(after) {
        frame.set_cursor_position(position);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Node;

    #[test]
    fn guides_join_each_row_to_its_parent_and_siblings() {
        let rows: Vec<Row> = [0, 1, 2, 2, 1, 0, 1]
            .iter()
            .enumerate()
            .map(|(i, &depth)| Row::new(Node::Todo(i as i64), depth))
            .collect();
        let (first, rest): (Vec<String>, Vec<String>) = guides(&rows).into_iter().unzip();
        assert_eq!(first, ["", "├─ ", "│ ├─ ", "│ └─ ", "└─ ", "", "└─ "]);
        // the lines a row wraps onto carry on the lines that go past it
        assert_eq!(rest, ["│", "│ │", "│ │  ", "│    ", "   ", "│", "   "]);
    }
}
