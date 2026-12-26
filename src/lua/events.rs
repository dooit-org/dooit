//! The events `dooit.on(name, fn)` can listen to
//!
//! App code builds an `Event` (name and arguments, worked out when it
//! happens) and queues it with `App::fire`; `App::run_lua` calls the
//! handlers later, in the order the events happened.

use chrono::NaiveDateTime;

use super::values::{Arg, field_value, todo_record, workspace_record};
use crate::app::Mode;
use crate::store::{FieldChange, Id, Life, Store, Todo, TodoField, Workspace};

/// Every event name, in the order the docs list them
pub const EVENTS: &[&str] = &[
    "startup",
    "shutdown",
    "mode_changed",
    "workspace_selected",
    "todo_selected",
    "workspace_removed",
    "todo_removed",
    "workspace_description_changed",
    "todo_description_changed",
    "todo_due_changed",
    "todo_status_changed",
    "todo_effort_changed",
    "todo_recurrence_changed",
    "todo_urgency_changed",
];

/// Something that happened, with the arguments its handlers get
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// One of `EVENTS`
    pub name: &'static str,
    pub args: Vec<Arg>,
    /// The store's clock when it happened (`App::fire` sets it), so a
    /// handle in `args` never reaches an item that took a removed one's id
    /// before the handlers ran
    pub at: Life,
}

impl Event {
    fn new(name: &'static str, args: Vec<Arg>) -> Self {
        debug_assert!(EVENTS.contains(&name), "{name}");
        Event { name, args, at: 0 }
    }

    /// Once the config is loaded, before the first key
    pub fn startup() -> Self {
        Event::new("startup", Vec::new())
    }

    /// When dooit quits
    pub fn shutdown() -> Self {
        Event::new("shutdown", Vec::new())
    }

    /// `(old, new)`, as `"NORMAL"`, `"INSERT"`, ...
    pub fn mode_changed(old: Mode, new: Mode) -> Self {
        let name = |mode: Mode| Arg::Text(mode.name().to_string());
        Event::new("mode_changed", vec![name(old), name(new)])
    }

    /// `(workspace)`: the newly highlighted workspace, `nil` when none is
    pub fn workspace_selected(id: Option<Id>) -> Self {
        let arg = id.map_or(Arg::Nil, Arg::Workspace);
        Event::new("workspace_selected", vec![arg])
    }

    /// `(todo)`: the newly highlighted todo, `nil` when none is
    pub fn todo_selected(id: Option<Id>) -> Self {
        let arg = id.map_or(Arg::Nil, Arg::Todo);
        Event::new("todo_selected", vec![arg])
    }

    /// `(record)`: the removed workspace's last values, as a table
    pub fn workspace_removed(workspace: &Workspace) -> Self {
        Event::new("workspace_removed", vec![workspace_record(workspace)])
    }

    /// `(record)`: the removed todo's last values, as a table
    pub fn todo_removed(todo: &Todo, now: NaiveDateTime) -> Self {
        Event::new("todo_removed", vec![todo_record(todo, now)])
    }

    /// `(workspace, old, new)`
    pub fn workspace_description_changed(id: Id, old: String, new: String) -> Self {
        Event::new(
            "workspace_description_changed",
            vec![Arg::Workspace(id), Arg::Text(old), Arg::Text(new)],
        )
    }

    /// `(todo, old, new)`, named after the field (`todo_due_changed`); old
    /// and new read like the handle's field
    pub fn todo_changed(change: &FieldChange, store: &Store, now: NaiveDateTime) -> Self {
        let name = match change.new {
            TodoField::Description(_) => "todo_description_changed",
            TodoField::Due(_) => "todo_due_changed",
            TodoField::Effort(_) => "todo_effort_changed",
            TodoField::Recurrence(_) => "todo_recurrence_changed",
            TodoField::Urgency(_) => "todo_urgency_changed",
            TodoField::Pending(_) => "todo_status_changed",
        };
        let value = |field: &TodoField| field_value(field, store, change.id, now);
        Event::new(
            name,
            vec![Arg::Todo(change.id), value(&change.old), value(&change.new)],
        )
    }
}
