//! `config.lua` code that runs while the screen is drawn: column formatters
//! (`dooit.formatter`) and the dashboard (`dooit.dashboard`)
//!
//! Drawing only has `&App`, so these lend it read-only (`lend_ref`): handles
//! read, changes raise an error. They run on every draw, so they should be
//! quick; a call is stopped after `DRAW_TIME_LIMIT`, and a hook stopped that
//! way isn't used again. Any failure falls back to the `config.toml` look
//! for that draw, and its message is notified on the next tick, once per
//! distinct message (drawing can't notify, see `Script::drawing_error`).

use mlua::{Function, MultiValue, Value};

use super::styled::to_markup;
use super::values::{Arg, todo_field};
use super::{TOO_LONG, error_message, lend_ref, to_lua};
use crate::app::App;
use crate::dashboard::{Entry, Stats};
use crate::format::TodoColumn;
use crate::markup::Markup;
use crate::store::{Todo, Workspace};

/// What `dooit.formatter` can format: `<model>.<column>`
pub const FORMATTERS: &[&str] = &[
    "todo.status",
    "todo.description",
    "todo.due",
    "todo.urgency",
    "todo.effort",
    "todo.recurrence",
    "workspace.description",
];

/// The formatter key of a todo column
fn todo_key(column: TodoColumn) -> &'static str {
    match column {
        TodoColumn::Status => "todo.status",
        TodoColumn::Description => "todo.description",
        TodoColumn::Due => "todo.due",
        TodoColumn::Urgency => "todo.urgency",
        TodoColumn::Effort => "todo.effort",
        TodoColumn::Recurrence => "todo.recurrence",
    }
}

/// Whether `config.lua` formats this todo column (so a draw can skip asking
/// for each row)
pub fn formats_todo_column(app: &App, column: TodoColumn) -> bool {
    app.lua
        .as_ref()
        .is_some_and(|s| s.formatter(todo_key(column)).is_some())
}

/// A todo's column as `config.lua`'s formatter gives it: `None` when there's
/// no formatter, it returned `nil` or it failed (use the TOML formatting)
///
/// The formatter gets the field's value (as the handle field reads it:
/// `"pending"`, the description, `"2026-12-25 10:30:00"` or `nil`, a number,
/// `"1w"` or `nil`) and the todo's handle.
pub fn format_todo(app: &App, todo: &Todo, column: TodoColumn) -> Option<Markup> {
    let key = todo_key(column);
    let func = app.lua.as_ref()?.formatter(key)?;
    let value = todo_field(app, todo.id, column.name()).unwrap_or(Arg::Nil);
    let result = call(app, &func, vec![value, Arg::Todo(todo.id)]);
    markup_or_report(app, Some(key), result)
}

/// A workspace's description as `config.lua`'s `workspace.description`
/// formatter gives it (`None`: use the TOML formatting)
pub fn format_workspace(app: &App, workspace: &Workspace) -> Option<Markup> {
    let key = "workspace.description";
    let func = app.lua.as_ref()?.formatter(key)?;
    let args = vec![
        Arg::Text(workspace.description.clone()),
        Arg::Workspace(workspace.id),
    ];
    let result = call(app, &func, args);
    markup_or_report(app, Some(key), result)
}

/// The dashboard as `config.lua`'s `dooit.dashboard` function gives it, run
/// on every draw: `None` when there's none, it returned `nil` or it failed
/// (use `[dashboard]`)
///
/// The function gets the counts the TOML placeholders have (`due_today`,
/// `overdue`, `pending`, `completed`, `total`) and returns a list of lines:
/// each a string (literal), styled text or a list of pieces. A line with
/// newlines keeps its shape, like a TOML multi-line entry. A single text is
/// one line.
pub fn dashboard(app: &App) -> Option<Vec<Entry>> {
    let func = app.lua.as_ref()?.dashboard()?;
    let stats = Stats::count(&app.store, app.now());
    let count = |n: usize| Arg::Int(n as i64);
    let stats = Arg::Record(vec![
        ("due_today", count(stats.due_today)),
        ("overdue", count(stats.overdue)),
        ("pending", count(stats.pending)),
        ("completed", count(stats.completed)),
        ("total", count(stats.total)),
    ]);
    let result = call(app, &func, vec![stats]).and_then(|value| match value {
        Value::Nil => Ok(None),
        Value::Table(lines) => {
            let mut entries = Vec::new();
            for line in lines.sequence_values::<Value>() {
                let line = line.map_err(|e| error_message(&e))?;
                let markup = to_markup(line)?.unwrap_or_default();
                entries.push(Entry::new(&markup));
            }
            Ok(Some(entries))
        }
        other => Ok(to_markup(other)?.map(|markup| vec![Entry::new(&markup)])),
    });
    match result {
        Ok(entries) => entries,
        Err(message) => {
            report(app, None, message);
            None
        }
    }
}

/// Calls a drawing hook with the app lent read-only
fn call(app: &App, func: &Function, args: Vec<Arg>) -> Result<Value, String> {
    let Some(lua) = app.lua.as_ref().map(|s| s.lua()) else {
        return Ok(Value::Nil);
    };
    lend_ref(&lua, app, |lua| {
        let args = args
            .into_iter()
            .map(|arg| to_lua(lua, arg))
            .collect::<mlua::Result<MultiValue>>()?;
        func.call::<Value>(args)
    })
    .map_err(|e| error_message(&e))
}

/// A formatter's value as text, its failure reported
fn markup_or_report(
    app: &App,
    formatter: Option<&str>,
    result: Result<Value, String>,
) -> Option<Markup> {
    match result.and_then(to_markup) {
        Ok(markup) => markup,
        Err(message) => {
            report(app, formatter, message);
            None
        }
    }
}

/// Keeps a drawing hook's error for the next tick; a hook that took too long
/// isn't called again
fn report(app: &App, formatter: Option<&str>, message: String) {
    let Some(script) = &app.lua else {
        return;
    };
    let name = match formatter {
        Some(key) => format!("the {key} formatter"),
        None => "the dashboard".to_string(),
    };
    let message = if message.ends_with(TOO_LONG) {
        script.drop_drawing_hook(formatter);
        format!("{name} in config.lua took too long, so dooit stopped using it")
    } else {
        format!("{name} failed: {message}")
    };
    script.drawing_error(message);
}
