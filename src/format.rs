//! How each todo column looks
//!
//! The one place that turns a todo's fields into styled cell text. Only the
//! Python defaults live here for now; the `[todo.*]` options (ticket 09) and
//! Lua formatters (ticket 14) will hook in here so every pane picks them up.

use chrono::{NaiveDateTime, TimeDelta, Timelike};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::store::{Status, Todo};
use crate::theme::Theme;

/// A column of the todo pane, as named in `[layout] todos`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TodoColumn {
    Status,
    Description,
    Due,
    Urgency,
    Effort,
    Recurrence,
}

impl TodoColumn {
    pub const ALL: [TodoColumn; 6] = [
        TodoColumn::Status,
        TodoColumn::Description,
        TodoColumn::Due,
        TodoColumn::Urgency,
        TodoColumn::Effort,
        TodoColumn::Recurrence,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TodoColumn::Status => "status",
            TodoColumn::Description => "description",
            TodoColumn::Due => "due",
            TodoColumn::Urgency => "urgency",
            TodoColumn::Effort => "effort",
            TodoColumn::Recurrence => "recurrence",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }
}

/// The Python default `[layout] todos`
pub const DEFAULT_TODO_LAYOUT: [TodoColumn; 4] = [
    TodoColumn::Status,
    TodoColumn::Description,
    TodoColumn::Due,
    TodoColumn::Urgency,
];

/// A column's value as styled text; an empty line means "no value"
pub fn todo_cell(
    theme: &Theme,
    todo: &Todo,
    column: TodoColumn,
    now: NaiveDateTime,
) -> Line<'static> {
    match column {
        TodoColumn::Status => status(theme, todo.status(now)),
        TodoColumn::Description => Line::from(todo.description.clone()),
        TodoColumn::Due => todo.due.map(due).unwrap_or_default(),
        TodoColumn::Urgency => urgency(theme, todo.urgency),
        TodoColumn::Effort => Line::from(todo.effort.to_string()),
        TodoColumn::Recurrence => todo
            .recurrence
            .map(|r| Line::from(recurrence_string(r)))
            .unwrap_or_default(),
    }
}

/// What an empty value shows: a dim `-`, centred by the caller
///
/// Rich's `dim`, which Textual turns into a colour (see `theme::DIM_FACTOR`);
/// the panes do the same once the row is drawn, as the colour depends on it.
pub fn placeholder() -> Line<'static> {
    Line::from(Span::styled("-", Style::new().add_modifier(Modifier::DIM)))
}

/// The text a column's editor starts with
///
/// Python also sizes columns by it: a column is at least one wider than this,
/// leaving room for the editor's cursor.
pub fn edit_value(todo: &Todo, column: TodoColumn, now: NaiveDateTime) -> String {
    match column {
        TodoColumn::Status => match todo.status(now) {
            Status::Pending => "o",
            Status::Completed => "x",
            Status::Overdue => "!",
        }
        .to_string(),
        TodoColumn::Description => todo.description.clone(),
        TodoColumn::Due => match todo.due {
            None => String::new(),
            Some(due) if has_time(due) => due.format("%Y-%m-%d %H:%M").to_string(),
            Some(due) => due.format("%Y-%m-%d").to_string(),
        },
        TodoColumn::Urgency if todo.urgency == 0 => String::new(),
        TodoColumn::Urgency => todo.urgency.to_string(),
        TodoColumn::Effort => todo.effort.to_string(),
        TodoColumn::Recurrence => todo.recurrence.map(recurrence_string).unwrap_or_default(),
    }
}

/// How wide a fixed column must be for one todo, like Python's `_get_attr_width`
pub fn todo_cell_width(
    theme: &Theme,
    todo: &Todo,
    column: TodoColumn,
    now: NaiveDateTime,
) -> usize {
    let shown = todo_cell(theme, todo, column, now).width().max(1);
    let edited = edit_value(todo, column, now).chars().count() + 1;
    shown.max(edited)
}

fn status(theme: &Theme, status: Status) -> Line<'static> {
    let (text, color) = match status {
        Status::Pending => ("o", theme.yellow),
        Status::Completed => ("x", theme.green),
        Status::Overdue => ("!", theme.red),
    };
    Line::from(Span::styled(
        text,
        Style::new().fg(color).add_modifier(Modifier::BOLD),
    ))
}

fn due(due: NaiveDateTime) -> Line<'static> {
    let mut text = due.format("%Y-%m-%d").to_string();
    if has_time(due) {
        text.push_str(&due.format(" (%H:%M)").to_string());
    }
    Line::from(text)
}

/// Python shows the time when the hour or minute isn't zero (seconds don't count)
fn has_time(value: NaiveDateTime) -> bool {
    value.hour() != 0 || value.minute() != 0
}

fn urgency(theme: &Theme, urgency: i64) -> Line<'static> {
    if urgency == 0 {
        return Line::default();
    }
    let level = urgency.clamp(1, 4) as usize;
    let color = [theme.green, theme.yellow, theme.orange, theme.red][level - 1];
    Line::from(Span::styled(
        format!("!{level}"),
        Style::new().fg(color).add_modifier(Modifier::BOLD),
    ))
}

/// A recurrence as its largest whole unit: `2w`, `3d`, `5h`, `10m`
pub fn recurrence_string(value: TimeDelta) -> String {
    let days = value.num_days();
    let seconds = value.num_seconds() - days * 86_400;
    if days >= 7 && days % 7 == 0 {
        format!("{}w", days / 7)
    } else if days > 0 {
        format!("{days}d")
    } else if seconds >= 3600 {
        format!("{}h", seconds / 3600)
    } else if seconds >= 60 {
        format!("{}m", seconds / 60)
    } else {
        "?".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    fn at(value: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn now() -> NaiveDateTime {
        at("2026-12-25 10:30:00")
    }

    fn todo() -> Todo {
        Todo {
            id: 1,
            order_index: 0,
            description: "Buy milk".into(),
            due: None,
            effort: 0,
            recurrence: None,
            urgency: 1,
            pending: true,
            parent_workspace: Some(1),
            parent_todo: None,
        }
    }

    fn text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    fn fg(line: &Line) -> Option<Color> {
        line.spans[0].style.fg
    }

    fn bold(line: &Line) -> bool {
        line.spans[0].style.add_modifier.contains(Modifier::BOLD)
    }

    #[test]
    fn status_shows_a_coloured_bold_letter() {
        let theme = Theme::nord();
        let mut t = todo();
        let cell = |t: &Todo| todo_cell(&theme, t, TodoColumn::Status, now());

        assert_eq!(text(&cell(&t)), "o");
        assert_eq!(fg(&cell(&t)), Some(theme.yellow));
        assert!(bold(&cell(&t)));

        t.due = Some(at("2026-12-24 00:00:00"));
        assert_eq!(text(&cell(&t)), "!");
        assert_eq!(fg(&cell(&t)), Some(theme.red));

        t.pending = false;
        assert_eq!(text(&cell(&t)), "x");
        assert_eq!(fg(&cell(&t)), Some(theme.green));
    }

    #[test]
    fn due_shows_the_time_only_when_it_isnt_midnight() {
        let theme = Theme::nord();
        let mut t = todo();
        let cell = |t: &Todo| text(&todo_cell(&theme, t, TodoColumn::Due, now()));

        assert_eq!(cell(&t), "");
        t.due = Some(at("2027-01-02 00:00:00"));
        assert_eq!(cell(&t), "2027-01-02");
        t.due = Some(at("2027-01-02 00:00:59"));
        assert_eq!(cell(&t), "2027-01-02");
        t.due = Some(at("2027-01-02 14:05:00"));
        assert_eq!(cell(&t), "2027-01-02 (14:05)");
        t.due = Some(at("2027-01-02 09:00:00"));
        assert_eq!(cell(&t), "2027-01-02 (09:00)");
    }

    #[test]
    fn urgency_levels_have_their_own_colours() {
        let theme = Theme::nord();
        let mut t = todo();
        let expected = [
            (1, "!1", theme.green),
            (2, "!2", theme.yellow),
            (3, "!3", theme.orange),
            (4, "!4", theme.red),
            (9, "!4", theme.red),
        ];
        for (level, label, color) in expected {
            t.urgency = level;
            let cell = todo_cell(&theme, &t, TodoColumn::Urgency, now());
            assert_eq!(text(&cell), label);
            assert_eq!(fg(&cell), Some(color));
            assert!(bold(&cell));
        }
        t.urgency = 0;
        assert_eq!(text(&todo_cell(&theme, &t, TodoColumn::Urgency, now())), "");
    }

    #[test]
    fn effort_and_recurrence_defaults() {
        let theme = Theme::nord();
        let mut t = todo();
        assert_eq!(text(&todo_cell(&theme, &t, TodoColumn::Effort, now())), "0");
        assert_eq!(
            text(&todo_cell(&theme, &t, TodoColumn::Recurrence, now())),
            ""
        );
        t.recurrence = Some(TimeDelta::days(14));
        assert_eq!(
            text(&todo_cell(&theme, &t, TodoColumn::Recurrence, now())),
            "2w"
        );
    }

    #[test]
    fn recurrence_uses_the_largest_whole_unit() {
        assert_eq!(recurrence_string(TimeDelta::days(21)), "3w");
        assert_eq!(recurrence_string(TimeDelta::days(10)), "10d");
        assert_eq!(recurrence_string(TimeDelta::hours(5)), "5h");
        assert_eq!(recurrence_string(TimeDelta::minutes(90)), "1h");
        assert_eq!(recurrence_string(TimeDelta::minutes(10)), "10m");
        assert_eq!(recurrence_string(TimeDelta::seconds(5)), "?");
    }

    #[test]
    fn columns_leave_room_for_the_editor_cursor() {
        let theme = Theme::nord();
        let mut t = todo();
        let width = |t: &Todo, c| todo_cell_width(&theme, t, c, now());

        // "o" edits as "o", plus one for the cursor
        assert_eq!(width(&t, TodoColumn::Status), 2);
        // empty: the placeholder and the cursor both take one
        assert_eq!(width(&t, TodoColumn::Due), 1);
        t.due = Some(at("2027-01-02 00:00:00"));
        assert_eq!(width(&t, TodoColumn::Due), 11);
        // "2027-01-02 (14:05)" is wider than "2027-01-02 14:05|"
        t.due = Some(at("2027-01-02 14:05:00"));
        assert_eq!(width(&t, TodoColumn::Due), 18);
        assert_eq!(width(&t, TodoColumn::Urgency), 2);
        t.urgency = 0;
        assert_eq!(width(&t, TodoColumn::Urgency), 1);
    }

    #[test]
    fn column_names_round_trip() {
        for column in TodoColumn::ALL {
            assert_eq!(TodoColumn::from_name(column.name()), Some(column));
        }
        assert_eq!(TodoColumn::from_name("colour"), None);
    }
}
