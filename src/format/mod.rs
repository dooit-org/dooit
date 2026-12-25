//! How each column looks
//!
//! The one place that turns a todo's or workspace's fields into styled cell
//! text, following the `[todo.*]` and `[workspace.description]` settings
//! (`options`). `config.lua`'s formatters (`dooit.formatter`) are tried
//! first here, so every pane picks them up; one returning `nil` (or failing)
//! falls through to the TOML formatting. A Lua formatter's text replaces
//! the TOML look of that cell entirely.

mod description;
mod options;

pub use description::{Counts, percent};
pub use options::{
    Children, DescriptionFormat, DueFormat, Formats, IconFormat, PerStatus, StyledText, Today,
    UrgencyFormat,
};

use std::cell::RefCell;
use std::collections::HashMap;

use chrono::{Datelike, NaiveDateTime, TimeDelta, Timelike};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::App;
use crate::lua::drawing;
use crate::markup::{Markup, TextStyle};
use crate::store::{Id, Status, Store, Todo, Workspace};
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

/// Formats cells with the column settings and theme in effect
///
/// Built for each draw (`for_app`); `config.lua`'s formatters are tried
/// first, falling back to the settings.
pub struct Formatter<'a> {
    pub theme: &'a Theme,
    pub formats: &'a Formats,
    pub store: &'a Store,
    pub now: NaiveDateTime,
    /// The app, for `config.lua`'s formatters; `None` formats with the
    /// settings only
    app: Option<&'a App>,
    /// What the Lua formatters gave in this draw (columns are sized and
    /// then drawn, so each cell is asked for twice)
    from_lua: RefCell<HashMap<(Id, TodoColumn), Option<Markup>>>,
}

impl<'a> Formatter<'a> {
    /// Formatting with these settings only, no Lua
    pub fn new(
        theme: &'a Theme,
        formats: &'a Formats,
        store: &'a Store,
        now: NaiveDateTime,
    ) -> Self {
        Formatter {
            theme,
            formats,
            store,
            now,
            app: None,
            from_lua: RefCell::default(),
        }
    }

    /// The app's settings and theme, and its `config.lua` formatters
    pub fn for_app(app: &'a App) -> Self {
        Formatter {
            app: Some(app),
            ..Formatter::new(&app.theme, &app.formats, &app.store, app.now())
        }
    }
}

impl Formatter<'_> {
    /// A column's value as styled text; an empty line means "no value"
    pub fn todo_cell(&self, todo: &Todo, column: TodoColumn) -> Line<'static> {
        self.todo_markup(todo, column).line(self.theme)
    }

    /// A column's value before colours are looked up: the Lua formatter's,
    /// or else the settings'
    pub fn todo_markup(&self, todo: &Todo, column: TodoColumn) -> Markup {
        match self.lua_markup(todo, column) {
            Some(markup) => markup,
            None => self.toml_markup(todo, column),
        }
    }

    /// The Lua formatter's text for a cell, asked for once per draw
    fn lua_markup(&self, todo: &Todo, column: TodoColumn) -> Option<Markup> {
        let app = self.app?;
        if !drawing::formats_todo_column(app, column) {
            return None;
        }
        let key = (todo.id, column);
        if let Some(known) = self.from_lua.borrow().get(&key) {
            return known.clone();
        }
        let markup = drawing::format_todo(app, todo, column);
        self.from_lua.borrow_mut().insert(key, markup.clone());
        markup
    }

    /// A column's value as the settings format it
    fn toml_markup(&self, todo: &Todo, column: TodoColumn) -> Markup {
        let formats = self.formats;
        match column {
            TodoColumn::Status => styled(match todo.status(self.now) {
                Status::Pending => &formats.status.pending,
                Status::Completed => &formats.status.completed,
                Status::Overdue => &formats.status.overdue,
            }),
            TodoColumn::Description => {
                formats
                    .todo_description
                    .render(&todo.description, todo.is_completed(), || {
                        let children = self.store.child_todos(todo.id);
                        self.counts(&children, 0)
                    })
            }
            TodoColumn::Due => self.due(todo),
            TodoColumn::Urgency => urgency(&formats.urgency, todo.urgency),
            TodoColumn::Effort if todo.effort == 0 && !formats.effort.show_zero => {
                Markup::default()
            }
            TodoColumn::Effort => with_icon(&formats.effort, todo.effort.to_string()),
            TodoColumn::Recurrence => todo
                .recurrence
                .map(|r| with_icon(&formats.recurrence, recurrence_string(r)))
                .unwrap_or_default(),
        }
    }

    /// How wide a fixed column must be for one todo, like Python's
    /// `_get_attr_width`
    pub fn todo_cell_width(&self, todo: &Todo, column: TodoColumn) -> usize {
        let shown = self.todo_cell(todo, column).width().max(1);
        let edited = edit_value(todo, column, self.now).chars().count() + 1;
        shown.max(edited)
    }

    /// A workspace's description column
    pub fn workspace_description(&self, workspace: &Workspace) -> Line<'static> {
        if let Some(markup) = self
            .app
            .and_then(|app| drawing::format_workspace(app, workspace))
        {
            return markup.line(self.theme);
        }
        self.formats
            .workspace_description
            .render(&workspace.description, false, || {
                let todos = self.store.workspace_todos(workspace.id);
                let workspaces = self.store.child_workspaces(workspace.id).len();
                self.counts(&todos, workspaces)
            })
            .line(self.theme)
    }

    fn counts(&self, todos: &[Id], workspaces: usize) -> Counts {
        let done = todos
            .iter()
            .filter_map(|id| self.store.todo(*id))
            .filter(|t| t.is_completed())
            .count();
        Counts {
            done,
            total: todos.len(),
            workspaces,
        }
    }

    fn due(&self, todo: &Todo) -> Markup {
        let Some(due) = todo.due else {
            return Markup::default();
        };
        let format = &self.formats.due;
        let mut style = format.style.clone();
        let mut text = if format.casual {
            casual_date(due, self.now)
        } else {
            strftime(due, &format.date_format)
        };
        if let Some(today) = &format.today
            && due.date() == self.now.date()
        {
            style = style.patch(&today.style);
            if let Some(replacement) = &today.text {
                text = replacement.clone();
            }
        }
        if has_time(due) && !format.time_format.is_empty() {
            text.push(' ');
            text.push_str(&strftime(due, &format.time_format));
        }
        let icon = match todo.status(self.now) {
            Status::Pending => &format.icons.pending,
            Status::Completed => &format.icons.completed,
            Status::Overdue => &format.icons.overdue,
        };
        let mut markup = styled(icon);
        markup.push(text, style);
        markup
    }
}

fn styled(text: &StyledText) -> Markup {
    let mut markup = Markup::default();
    markup.push(text.text.clone(), text.style.clone());
    markup
}

/// `%b %d`, plus ` '%y` when it isn't this year, like dooit-extras'
/// `due_casual_format` (its time part is `time_format`)
fn casual_date(due: NaiveDateTime, now: NaiveDateTime) -> String {
    let pattern = if due.year() == now.year() {
        "%b %d"
    } else {
        "%b %d '%y"
    };
    strftime(due, pattern)
}

/// A strftime pattern applied, without panicking on a bad one (the config
/// check reports those; this shows the pattern as written)
pub fn strftime(value: NaiveDateTime, pattern: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    match write!(out, "{}", value.format(pattern)) {
        Ok(()) => out,
        Err(_) => pattern.to_string(),
    }
}

/// An icon before the value: the style covers both, or the icon only
fn with_icon(format: &IconFormat, value: String) -> Markup {
    let mut markup = Markup::default();
    if format.style_icon_only {
        markup.push(format.icon.clone(), format.style.clone());
        markup.push(value, TextStyle::default());
    } else {
        markup.push(format!("{}{value}", format.icon), format.style.clone());
    }
    markup
}

fn urgency(format: &UrgencyFormat, urgency: i64) -> Markup {
    if urgency == 0 {
        return Markup::default();
    }
    let index = urgency.clamp(1, 4) as usize - 1;
    let style = format
        .style
        .patch(&TextStyle::fg(format.colors[index].clone()));
    let mut markup = Markup::default();
    markup.push(format.icons[index].clone(), style);
    markup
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

/// Python shows the time when the hour or minute isn't zero (seconds don't count)
fn has_time(value: NaiveDateTime) -> bool {
    value.hour() != 0 || value.minute() != 0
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

    /// One cell with these settings, in nord
    fn cell_with(formats: &Formats, todo: &Todo, column: TodoColumn) -> Line<'static> {
        let store = Store::open_in_memory().unwrap();
        let theme = Theme::nord();
        formatter(&theme, formats, &store).todo_cell(todo, column)
    }

    fn formatter<'a>(theme: &'a Theme, formats: &'a Formats, store: &'a Store) -> Formatter<'a> {
        Formatter::new(theme, formats, store, now())
    }

    fn todo_cell(_: &Theme, todo: &Todo, column: TodoColumn, _: NaiveDateTime) -> Line<'static> {
        cell_with(&Formats::default(), todo, column)
    }

    fn todo_cell_width(_: &Theme, todo: &Todo, column: TodoColumn, _: NaiveDateTime) -> usize {
        let store = Store::open_in_memory().unwrap();
        let (theme, formats) = (Theme::nord(), Formats::default());
        formatter(&theme, &formats, &store).todo_cell_width(todo, column)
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

    fn spans(line: &Line) -> Vec<(String, Option<Color>, Modifier)> {
        line.spans
            .iter()
            .map(|s| (s.content.to_string(), s.style.fg, s.style.add_modifier))
            .collect()
    }

    fn span(text: &str, fg: Option<Color>, add: Modifier) -> (String, Option<Color>, Modifier) {
        (text.into(), fg, add)
    }

    const NONE: Modifier = Modifier::empty();

    #[test]
    fn casual_dates_drop_the_year_when_its_this_year() {
        let formats = Formats {
            due: DueFormat {
                casual: true,
                ..Formats::default().due
            },
            ..Formats::default()
        };
        let mut t = todo();
        let cell = |t: &Todo| text(&cell_with(&formats, t, TodoColumn::Due));
        t.due = Some(at("2026-12-27 00:00:00"));
        assert_eq!(cell(&t), "Dec 27");
        t.due = Some(at("2027-01-02 00:00:00"));
        assert_eq!(cell(&t), "Jan 02 '27");
        t.due = Some(at("2026-03-04 14:05:00"));
        assert_eq!(cell(&t), "Mar 04 (14:05)");
    }

    #[test]
    fn date_and_time_formats_are_strftime() {
        let formats = Formats {
            due: DueFormat {
                date_format: "%d/%m".into(),
                time_format: "@%H".into(),
                ..Formats::default().due
            },
            ..Formats::default()
        };
        let mut t = todo();
        t.due = Some(at("2027-01-02 14:05:00"));
        assert_eq!(text(&cell_with(&formats, &t, TodoColumn::Due)), "02/01 @14");
        // an empty time format never shows the time
        let formats = Formats {
            due: DueFormat {
                time_format: String::new(),
                ..formats.due
            },
            ..formats
        };
        assert_eq!(text(&cell_with(&formats, &t, TodoColumn::Due)), "02/01");
        // a bad pattern shows as written rather than panicking
        assert_eq!(strftime(at("2027-01-02 14:05:00"), "%Q"), "%Q");
    }

    #[test]
    fn today_replaces_the_date_and_styles_over_the_due_style() {
        let theme = Theme::nord();
        let formats = Formats {
            due: DueFormat {
                style: TextStyle::fg("blue").with(Modifier::ITALIC),
                today: Some(Today {
                    text: Some("Today".into()),
                    style: TextStyle::from_settings(Some("red"), None, Some(true)),
                }),
                ..Formats::default().due
            },
            ..Formats::default()
        };
        let mut t = todo();
        t.due = Some(at("2026-12-25 18:00:00"));
        assert_eq!(
            spans(&cell_with(&formats, &t, TodoColumn::Due)),
            [span(
                "Today (18:00)",
                Some(theme.red),
                Modifier::ITALIC | Modifier::BOLD
            )]
        );
        t.due = Some(at("2026-12-26 00:00:00"));
        assert_eq!(
            spans(&cell_with(&formats, &t, TodoColumn::Due)),
            [span("2026-12-26", Some(theme.blue), Modifier::ITALIC)]
        );
    }

    #[test]
    fn due_icons_follow_the_status() {
        let theme = Theme::nord();
        let mut formats = Formats::default();
        formats.due.icons.pending.text = "P ".into();
        formats.due.icons.completed.text = "C ".into();
        formats.due.icons.overdue.text = "O ".into();
        let mut t = todo();
        let cell = |t: &Todo| spans(&cell_with(&formats, t, TodoColumn::Due));

        // no date, no icon
        assert_eq!(cell(&t), []);
        t.due = Some(at("2026-12-26 00:00:00"));
        assert_eq!(
            cell(&t),
            [
                span("P ", Some(theme.yellow), NONE),
                span("2026-12-26", None, NONE)
            ]
        );
        t.due = Some(at("2026-12-24 00:00:00"));
        assert_eq!(cell(&t)[0], span("O ", Some(theme.red), NONE));
        t.pending = false;
        assert_eq!(cell(&t)[0], span("C ", Some(theme.green), NONE));
    }

    #[test]
    fn status_and_urgency_take_their_settings() {
        let theme = Theme::nord();
        let mut formats = Formats::default();
        formats.status.pending = StyledText {
            text: "[ ]".into(),
            style: TextStyle::from_settings(Some("blue"), None, Some(false)),
        };
        formats.urgency.icons[1] = "  U2".into();
        formats.urgency.colors[1] = "purple".into();
        formats.urgency.style = TextStyle::from_settings(None, Some("background2"), None);
        let mut t = todo();
        t.urgency = 2;
        // literal brackets: status text isn't markup
        assert_eq!(
            spans(&cell_with(&formats, &t, TodoColumn::Status)),
            [span("[ ]", Some(theme.blue), NONE)]
        );
        let urgency = cell_with(&formats, &t, TodoColumn::Urgency);
        assert_eq!(spans(&urgency), [span("  U2", Some(theme.purple), NONE)]);
        assert_eq!(urgency.spans[0].style.bg, Some(theme.background2));
    }

    #[test]
    fn effort_icon_styles_all_or_just_the_icon() {
        let theme = Theme::nord();
        let mut formats = Formats::default();
        formats.effort.icon = "E ".into();
        formats.effort.style = TextStyle::fg("orange");
        let mut t = todo();
        t.effort = 3;
        assert_eq!(
            spans(&cell_with(&formats, &t, TodoColumn::Effort)),
            [span("E 3", Some(theme.orange), NONE)]
        );
        formats.effort.style_icon_only = true;
        assert_eq!(
            spans(&cell_with(&formats, &t, TodoColumn::Effort)),
            [span("E ", Some(theme.orange), NONE), span("3", None, NONE)]
        );
        t.effort = 0;
        assert_eq!(text(&cell_with(&formats, &t, TodoColumn::Effort)), "E 0");
        formats.effort.show_zero = false;
        assert_eq!(text(&cell_with(&formats, &t, TodoColumn::Effort)), "");
    }

    #[test]
    fn recurrence_icon_styles_all_or_just_the_icon() {
        let theme = Theme::nord();
        let mut formats = Formats::default();
        formats.recurrence.icon = "R ".into();
        formats.recurrence.style = TextStyle::fg("primary");
        formats.recurrence.style_icon_only = true;
        let mut t = todo();
        assert_eq!(text(&cell_with(&formats, &t, TodoColumn::Recurrence)), "");
        t.recurrence = Some(TimeDelta::days(3));
        assert_eq!(
            spans(&cell_with(&formats, &t, TodoColumn::Recurrence)),
            [
                span("R ", Some(theme.primary), NONE),
                span("3d", None, NONE)
            ]
        );
    }

    #[test]
    fn descriptions_count_their_children() {
        use crate::store::TodoParent;
        let mut store = Store::open_in_memory().unwrap();
        let work = store.add_workspace(None, "Work").unwrap();
        store.add_workspace(Some(work), "Sub").unwrap();
        let parent = store.add_todo(TodoParent::Workspace(work), "Plan").unwrap();
        for done in [true, false, false] {
            let child = store.add_todo(TodoParent::Todo(parent), "step").unwrap();
            let mut todo = store.todo(child).unwrap().clone();
            todo.pending = !done;
            store.save_todo(todo).unwrap();
        }
        let mut formats = Formats::default();
        formats.todo_description.format_with_children = Some(Markup::parse(
            "{description} {done}/{total} {remaining} {percent}%",
        ));
        formats.workspace_description.format_with_children = Some(Markup::parse(
            "{description} [primary]({workspaces}, {total})[/]",
        ));
        let theme = Theme::nord();
        let f = formatter(&theme, &formats, &store);

        let plan = store.todo(parent).unwrap();
        assert_eq!(
            text(&f.todo_cell(plan, TodoColumn::Description)),
            "Plan 1/3 2 33%"
        );
        let step = store.todo(store.child_todos(parent)[0]).unwrap();
        assert_eq!(text(&f.todo_cell(step, TodoColumn::Description)), "step");

        let line = f.workspace_description(store.workspace(work).unwrap());
        assert_eq!(text(&line), "Work (1, 1)");
        assert_eq!(line.spans[1].style.fg, Some(theme.primary));
        let sub = store.child_workspaces(work)[0];
        assert_eq!(
            text(&f.workspace_description(store.workspace(sub).unwrap())),
            "Sub"
        );
    }

    #[test]
    fn colours_follow_the_theme_in_use() {
        let mut formats = Formats::default();
        formats.todo_description.highlight_tags = Some("primary".into());
        let store = Store::open_in_memory().unwrap();
        let mut t = todo();
        t.description = "@x".into();
        for theme in Theme::builtins() {
            let line = formatter(&theme, &formats, &store).todo_cell(&t, TodoColumn::Description);
            assert_eq!(
                line.spans[0].style.fg,
                Some(theme.primary),
                "{}",
                theme.name
            );
        }
    }

    #[test]
    fn column_names_round_trip() {
        for column in TodoColumn::ALL {
            assert_eq!(TodoColumn::from_name(column.name()), Some(column));
        }
        assert_eq!(TodoColumn::from_name("colour"), None);
    }
}
