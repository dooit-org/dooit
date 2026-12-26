//! What Lua sees of workspaces and todos, as plain Rust values
//!
//! Every handle field read and every event argument is worked out here as an
//! `Arg`, without touching Lua, so the rules are in one place and testable;
//! `handles::to_lua` turns an `Arg` into a Lua value.

use chrono::{NaiveDateTime, Timelike};

use crate::app::App;
use crate::format::recurrence_string;
use crate::store::{Id, Node, Store, Todo, TodoField, Workspace};

/// A value on its way to Lua
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Nil,
    Bool(bool),
    Int(i64),
    Text(String),
    /// A live handle to a todo
    Todo(Id),
    /// A live handle to a workspace
    Workspace(Id),
    /// A sequence (`ws.todos`)
    List(Vec<Arg>),
    /// A plain table, for a removed item's last values
    Record(Vec<(&'static str, Arg)>),
}

impl From<Option<String>> for Arg {
    fn from(value: Option<String>) -> Self {
        value.map_or(Arg::Nil, Arg::Text)
    }
}

/// Every field a todo handle has, in the order the docs list them
pub const TODO_FIELDS: &[&str] = &[
    "id",
    "description",
    "due",
    "effort",
    "urgency",
    "recurrence",
    "status",
    "is_completed",
    "is_pending",
    "is_overdue",
    "is_due_today",
    "todos",
    "parent",
    "workspace",
];

/// Every field a workspace handle has
pub const WORKSPACE_FIELDS: &[&str] = &["id", "description", "todos", "workspaces", "parent"];

/// The todo fields that are plain values (no handles), which a removed
/// todo's record keeps
const TODO_VALUES: usize = 11;

/// A due date as Lua sees it: `2026-12-25 10:30:00`, with microseconds only
/// when there are some (Python's `isoformat(sep=" ")`); `todo:set` reads it
/// back
pub fn due_text(due: NaiveDateTime) -> String {
    let mut text = due.format("%Y-%m-%d %H:%M:%S").to_string();
    let micros = due.nanosecond() / 1000 % 1_000_000;
    if micros != 0 {
        text.push_str(&format!(".{micros:06}"));
    }
    text
}

/// The fields an item's handle has
pub fn fields(node: Node) -> &'static [&'static str] {
    match node {
        Node::Todo(_) => TODO_FIELDS,
        Node::Workspace(_) => WORKSPACE_FIELDS,
    }
}

/// A field's value, or `None` for a name the item's kind doesn't have. An
/// item that's gone reads `nil` for every field.
pub fn field(app: &App, node: Node, name: &str) -> Option<Arg> {
    if !fields(node).contains(&name) {
        return None;
    }
    let store = &app.store;
    Some(match node {
        Node::Todo(id) => {
            let Some(todo) = store.todo(id) else {
                return Some(Arg::Nil);
            };
            match name {
                "todos" => handles(store.children(node), Arg::Todo),
                "parent" => todo.parent_todo.map_or(Arg::Nil, Arg::Todo),
                "workspace" => store.todo_workspace(id).map_or(Arg::Nil, Arg::Workspace),
                _ => todo_value(todo, name, app.now()),
            }
        }
        Node::Workspace(id) => {
            let Some(workspace) = store.workspace(id).filter(|w| !w.is_root) else {
                return Some(Arg::Nil);
            };
            match name {
                "id" => Arg::Int(id),
                "description" => Arg::Text(workspace.description.clone()),
                "todos" => handles(store.workspace_todos(id), Arg::Todo),
                "workspaces" => handles(store.children(node), Arg::Workspace),
                // top-level workspaces have the hidden root as parent
                _ => workspace
                    .parent
                    .filter(|&p| p != store.root())
                    .map_or(Arg::Nil, Arg::Workspace),
            }
        }
    })
}

/// The plain fields of a todo
fn todo_value(todo: &Todo, name: &str, now: NaiveDateTime) -> Arg {
    match name {
        "id" => Arg::Int(todo.id),
        "description" => Arg::Text(todo.description.clone()),
        "due" => todo.due.map(due_text).into(),
        "effort" => Arg::Int(todo.effort),
        "urgency" => Arg::Int(todo.urgency),
        "recurrence" => todo.recurrence.map(recurrence_string).into(),
        "status" => Arg::Text(todo.status(now).name().to_string()),
        "is_completed" => Arg::Bool(todo.is_completed()),
        "is_pending" => Arg::Bool(todo.pending),
        "is_overdue" => Arg::Bool(todo.is_overdue(now)),
        "is_due_today" => Arg::Bool(todo.due.is_some_and(|d| d.date() == now.date())),
        _ => Arg::Nil,
    }
}

fn handles(ids: Vec<Id>, handle: fn(Id) -> Arg) -> Arg {
    Arg::List(ids.into_iter().map(handle).collect())
}

/// A removed todo's last values, as a plain table (a handle to it would read
/// `nil` everywhere)
pub fn todo_record(todo: &Todo, now: NaiveDateTime) -> Arg {
    Arg::Record(
        TODO_FIELDS[..TODO_VALUES]
            .iter()
            .map(|&name| (name, todo_value(todo, name, now)))
            .collect(),
    )
}

/// A removed workspace's last values
pub fn workspace_record(workspace: &Workspace) -> Arg {
    Arg::Record(vec![
        ("id", Arg::Int(workspace.id)),
        ("description", Arg::Text(workspace.description.clone())),
    ])
}

/// A changed field's value as the matching handle field reads it; the status
/// is worked out with the todo's current due date
pub fn field_value(field: &TodoField, store: &Store, id: Id, now: NaiveDateTime) -> Arg {
    match field {
        TodoField::Description(text) => Arg::Text(text.clone()),
        TodoField::Due(due) => due.map(due_text).into(),
        TodoField::Effort(n) | TodoField::Urgency(n) => Arg::Int(*n),
        TodoField::Recurrence(r) => r.map(recurrence_string).into(),
        TodoField::Pending(pending) => {
            let mut todo = store.todo(id).cloned();
            let status = todo.as_mut().map(|t| {
                t.pending = *pending;
                t.status(now).name()
            });
            let fallback = if *pending { "pending" } else { "completed" };
            Arg::Text(status.unwrap_or(fallback).to_string())
        }
    }
}

/// Every todo at any depth in tree order: each workspace's todos (depth
/// first), workspaces depth first; or just `workspace`'s own todo tree
pub fn all_todos(store: &Store, workspace: Option<Id>) -> Vec<Id> {
    fn todos_under(store: &Store, ids: Vec<Id>, out: &mut Vec<Id>) {
        for id in ids {
            out.push(id);
            todos_under(store, store.children(Node::Todo(id)), out);
        }
    }
    fn workspaces_under(store: &Store, parent: Id, out: &mut Vec<Id>) {
        for ws in store.children(Node::Workspace(parent)) {
            todos_under(store, store.workspace_todos(ws), out);
            workspaces_under(store, ws, out);
        }
    }
    let mut out = Vec::new();
    match workspace {
        Some(ws) => todos_under(store, store.workspace_todos(ws), &mut out),
        None => workspaces_under(store, store.root(), &mut out),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn due_dates_read_like_python_isoformat() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        assert_eq!(
            due_text(day.and_hms_opt(10, 30, 0).unwrap()),
            "2026-12-25 10:30:00"
        );
        assert_eq!(
            due_text(day.and_hms_micro_opt(10, 30, 0, 42).unwrap()),
            "2026-12-25 10:30:00.000042"
        );
    }

    #[test]
    fn records_keep_only_plain_values() {
        assert_eq!(TODO_FIELDS[TODO_VALUES - 1], "is_due_today");
        assert_eq!(TODO_FIELDS[TODO_VALUES], "todos");
    }
}
