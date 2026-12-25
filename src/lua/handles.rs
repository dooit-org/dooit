//! Live, read-only handles to workspaces and todos
//!
//! A handle stores only an id; every field read looks the item up in the
//! lent app (`values`), so it's always current, and a removed item reads
//! `nil`. A misspelt field is an error with a suggestion. Changes go only
//! through methods, which use the same `App` paths as keys: saved, events
//! fired, redrawn.

use mlua::{AnyUserData, Lua, MetaMethod, Table, UserData, UserDataMethods, Value};

use super::values::{Arg, TODO_FIELDS, WORKSPACE_FIELDS, todo_field, workspace_field};
use super::{raise, with_app, with_app_mut};
use crate::app::App;
use crate::config::problems::unknown_message;
use crate::edit::parse_todo_input;
use crate::format::TodoColumn;
use crate::store::{Id, TodoField, TodoParent};
use crate::tree::Node;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TodoHandle(pub Id);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkspaceHandle(pub Id);

/// Turns a value worked out in Rust into a Lua value
pub fn to_lua(lua: &Lua, arg: Arg) -> mlua::Result<Value> {
    Ok(match arg {
        Arg::Nil => Value::Nil,
        Arg::Bool(b) => Value::Boolean(b),
        Arg::Int(n) => Value::Integer(n),
        Arg::Text(text) => Value::String(lua.create_string(text)?),
        Arg::Todo(id) => Value::UserData(lua.create_userdata(TodoHandle(id))?),
        Arg::Workspace(id) => Value::UserData(lua.create_userdata(WorkspaceHandle(id))?),
        Arg::List(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for item in items {
                table.raw_push(to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
        Arg::Record(fields) => {
            let table = lua.create_table_with_capacity(0, fields.len())?;
            for (name, value) in fields {
                table.raw_set(name, to_lua(lua, value)?)?;
            }
            Value::Table(table)
        }
    })
}

/// A setting from `config.toml` as a Lua value (a Lua widget's options);
/// dates become text
pub fn toml_to_lua(lua: &Lua, value: &toml::Value) -> mlua::Result<Value> {
    Ok(match value {
        toml::Value::String(text) => Value::String(lua.create_string(text)?),
        toml::Value::Integer(n) => Value::Integer(*n),
        toml::Value::Float(n) => Value::Number(*n),
        toml::Value::Boolean(b) => Value::Boolean(*b),
        toml::Value::Datetime(d) => Value::String(lua.create_string(d.to_string())?),
        toml::Value::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for item in items {
                table.raw_push(toml_to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
        toml::Value::Table(fields) => {
            let table = lua.create_table_with_capacity(0, fields.len())?;
            for (key, value) in fields {
                table.raw_set(key.as_str(), toml_to_lua(lua, value)?)?;
            }
            Value::Table(table)
        }
    })
}

/// `item.<key>`, or an error naming the closest field
fn read_field(
    lua: &Lua,
    kind: &str,
    key: &str,
    fields: &[&str],
    read: impl FnOnce(&App) -> Option<Arg>,
) -> mlua::Result<Value> {
    match with_app(lua, read)? {
        Some(arg) => to_lua(lua, arg),
        None => {
            let message = unknown_message("field", key, fields.iter().copied());
            Err(raise(lua, format!("{kind}: {message}")))
        }
    }
}

/// Runs a change on the app, turning its error into a Lua error
fn change<R>(lua: &Lua, f: impl FnOnce(&mut App) -> Result<R, String>) -> mlua::Result<R> {
    with_app_mut(lua, f)?.map_err(|message| raise(lua, message))
}

impl UserData for TodoHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| {
            read_field(lua, "todo", &key, TODO_FIELDS, |app| {
                todo_field(app, this.0, &key)
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<TodoHandle>().is_ok_and(|o| o.0 == this.0))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("todo {}", this.0))
        });

        methods.add_method("toggle_complete", |lua, this, ()| {
            let id = this.0;
            change(lua, |app| {
                let pending = existing_todo(app, id)?.pending;
                app.set_todo_field(id, TodoField::Pending(!pending))
                    .map(|_| ())
            })
        });
        methods.add_method("set", |lua, this, spec: Table| {
            let id = this.0;
            let now = with_app(lua, App::now)?;
            let fields = todo_fields(lua, &spec, now, false)?;
            change(lua, |app| {
                existing_todo(app, id)?;
                for field in fields {
                    app.set_todo_field(id, field)?;
                }
                Ok(())
            })
        });
        methods.add_method("add_todo", |lua, this, spec: Value| {
            add_todo(lua, TodoParent::Todo(this.0), spec)
        });
        methods.add_method("remove", |lua, this, ()| {
            let id = this.0;
            change(lua, |app| {
                existing_todo(app, id)?;
                app.remove(Node::Todo(id)).map(|_| ())
            })
        });
    }
}

impl UserData for WorkspaceHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| {
            read_field(lua, "workspace", &key, WORKSPACE_FIELDS, |app| {
                workspace_field(app, this.0, &key)
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other
                .borrow::<WorkspaceHandle>()
                .is_ok_and(|o| o.0 == this.0))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("workspace {}", this.0))
        });

        methods.add_method("set", |lua, this, spec: Table| {
            let id = this.0;
            let description = workspace_spec(lua, Value::Table(spec))?;
            change(lua, |app| {
                existing_workspace(app, id)?;
                match description {
                    Some(text) => app.set_workspace_description(id, &text),
                    None => Ok(()),
                }
            })
        });
        methods.add_method("add_todo", |lua, this, spec: Value| {
            add_todo(lua, TodoParent::Workspace(this.0), spec)
        });
        methods.add_method("add_workspace", |lua, this, spec: Value| {
            let parent = this.0;
            let description = workspace_spec(lua, spec)?.unwrap_or_default();
            let id = change(lua, |app| {
                existing_workspace(app, parent)?;
                app.store
                    .add_workspace(Some(parent), &description)
                    .map_err(|e| e.to_string())
            })?;
            Ok(WorkspaceHandle(id))
        });
        methods.add_method("remove", |lua, this, ()| {
            let id = this.0;
            change(lua, |app| {
                existing_workspace(app, id)?;
                app.remove(Node::Workspace(id)).map(|_| ())
            })
        });
    }
}

fn existing_todo(app: &App, id: Id) -> Result<&crate::store::Todo, String> {
    app.store
        .todo(id)
        .ok_or_else(|| "this todo was removed".to_string())
}

fn existing_workspace(app: &App, id: Id) -> Result<(), String> {
    match app.store.workspace(id) {
        Some(w) if !w.is_root => Ok(()),
        _ => Err("this workspace was removed".into()),
    }
}

/// `add_todo{description = ..., due = ...}` (or just a description): a new
/// last child, with the other fields set as `set` would
fn add_todo(lua: &Lua, parent: TodoParent, spec: Value) -> mlua::Result<TodoHandle> {
    let now = with_app(lua, App::now)?;
    let fields = match spec {
        Value::String(text) => vec![TodoField::Description(text.to_str()?.to_string())],
        Value::Table(table) => todo_fields(lua, &table, now, true)?,
        Value::Nil => Vec::new(),
        other => return Err(raise(lua, expected_spec(&other))),
    };
    let id = change(lua, |app| {
        match parent {
            TodoParent::Workspace(ws) => existing_workspace(app, ws)?,
            TodoParent::Todo(id) => existing_todo(app, id).map(|_| ())?,
        }
        let description = fields.iter().find_map(|f| match f {
            TodoField::Description(text) => Some(text.as_str()),
            _ => None,
        });
        let id = app
            .store
            .add_todo(parent, description.unwrap_or_default())
            .map_err(|e| e.to_string())?;
        // a new pending todo reopens completed ancestors (decision B)
        app.reopen_ancestors(id)?;
        for field in fields {
            if !matches!(field, TodoField::Description(_)) {
                app.set_todo_field(id, field)?;
            }
        }
        Ok(id)
    })?;
    Ok(TodoHandle(id))
}

fn expected_spec(value: &Value) -> String {
    format!(
        "expected a description or a table of fields, got {}",
        value.type_name()
    )
}

/// The fields `set` (and `add_todo`) take
pub const SETTABLE: &[&str] = &["description", "due", "effort", "urgency", "recurrence"];

/// A table of todo fields, each parsed like the editor parses typed text;
/// any bad field is an error before anything changes. `false` or `""`
/// clears `due` and `recurrence`. In a fixed order, so `due` is in place
/// before `recurrence` looks at it.
fn todo_fields(
    lua: &Lua,
    spec: &Table,
    now: chrono::NaiveDateTime,
    adding: bool,
) -> mlua::Result<Vec<TodoField>> {
    let mut given: Vec<(TodoColumn, String)> = Vec::new();
    for pair in spec.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let Some(key) = key
            .as_string()
            .and_then(|k| k.to_str().ok().map(|k| k.to_string()))
        else {
            return Err(raise(lua, "field names must be text"));
        };
        let column = match TodoColumn::from_name(&key) {
            Some(column) if SETTABLE.contains(&key.as_str()) => column,
            _ => {
                let message = unknown_message("field", &key, SETTABLE.iter().copied());
                let hint = if key == "status" && !adding {
                    " (use todo:toggle_complete())"
                } else {
                    ""
                };
                return Err(raise(lua, format!("{message}{hint}")));
            }
        };
        let text = match &value {
            Value::String(s) => s.to_str()?.trim().to_string(),
            Value::Integer(n) => n.to_string(),
            Value::Number(n) if n.fract() == 0.0 && n.is_finite() => format!("{n:.0}"),
            Value::Boolean(false) => String::new(),
            other => {
                let message = format!("{key}: expected text, got {}", other.type_name());
                return Err(raise(lua, message));
            }
        };
        given.push((column, text));
    }
    given.sort_by_key(|(column, _)| SETTABLE.iter().position(|s| *s == column.name()));

    let mut fields = Vec::new();
    for (column, text) in given {
        match parse_todo_input(column, &text, now) {
            Ok(Some(field)) => fields.push(field),
            // the editor keeps the old value; a script gets told
            Ok(None) => return Err(raise(lua, format!("invalid due date '{text}'"))),
            Err(message) => return Err(raise(lua, message)),
        }
    }
    Ok(fields)
}

/// A workspace's `{description = ...}` (or just the description)
fn workspace_spec(lua: &Lua, spec: Value) -> mlua::Result<Option<String>> {
    match spec {
        Value::Nil => Ok(None),
        Value::String(text) => Ok(Some(text.to_str()?.to_string())),
        Value::Table(table) => {
            let mut description = None;
            for pair in table.pairs::<String, Value>() {
                let (key, value) = pair?;
                if key != "description" {
                    let message = unknown_message("field", &key, ["description"]);
                    return Err(raise(lua, message));
                }
                match value {
                    Value::String(text) => description = Some(text.to_str()?.to_string()),
                    other => {
                        let message =
                            format!("description: expected text, got {}", other.type_name());
                        return Err(raise(lua, message));
                    }
                }
            }
            Ok(description)
        }
        other => Err(raise(lua, expected_spec(&other))),
    }
}

/// The workspace a handle argument points at (`dooit.todos{workspace = ws}`)
pub fn workspace_id(value: &Value) -> Option<Id> {
    let Value::UserData(data) = value else {
        return None;
    };
    data.borrow::<WorkspaceHandle>().ok().map(|w| w.0)
}
