//! Live, read-only handles to workspaces and todos
//!
//! A handle stores an id and the item's life (`store::Life`); every field
//! read looks the item up in the lent app (`values`), so it's always
//! current. A removed item reads `nil`, and so does a new item that took
//! its id: the life tells them apart. A misspelt field is an error with a
//! suggestion. Changes go only through methods, which use the same `App`
//! paths as keys: saved, events fired, redrawn. A method on a removed item
//! does nothing and returns `nil`, like its fields.

use mlua::{AnyUserData, Lua, MetaMethod, Table, UserData, UserDataMethods, Value};

use super::values::{Arg, TODO_FIELDS, WORKSPACE_FIELDS, todo_field, workspace_field};
use super::{raise, with_app, with_app_mut};
use crate::app::App;
use crate::config::problems::unknown_message;
use crate::edit::parse_todo_input;
use crate::format::TodoColumn;
use crate::store::{Id, Life, Store, TodoField, TodoParent};
use crate::tree::Node;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TodoHandle {
    pub id: Id,
    life: Life,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkspaceHandle {
    pub id: Id,
    life: Life,
}

/// The life of a handle that reaches nothing: its item was already gone
const GONE: Life = Life::MAX;

/// The life a new handle gets: its item's, or `GONE` when there's no such
/// item, or when the handle is made from something that happened at `at`
/// and the id has been given up since
fn life(current: Option<Life>, at: Option<Life>) -> Life {
    match (current, at) {
        (Some(life), Some(at)) if life > at => GONE,
        (Some(life), _) => life,
        (None, _) => GONE,
    }
}

impl TodoHandle {
    /// A handle to the todo there now
    fn new(store: &Store, id: Id) -> Self {
        TodoHandle {
            id,
            life: life(store.todo_life(id), None),
        }
    }

    /// Whether the handle's todo is still there
    fn live(&self, store: &Store) -> bool {
        store.todo_life(self.id) == Some(self.life)
    }
}

impl WorkspaceHandle {
    /// A handle to the workspace there now
    fn new(store: &Store, id: Id) -> Self {
        WorkspaceHandle {
            id,
            life: life(store.workspace_life(id), None),
        }
    }

    /// Whether the handle's workspace is still there
    pub fn live(&self, store: &Store) -> bool {
        store.workspace_life(self.id) == Some(self.life)
    }
}

/// Turns a value worked out in Rust into a Lua value; handles reach the
/// items there now
pub fn to_lua(lua: &Lua, arg: Arg) -> mlua::Result<Value> {
    to_lua_at(lua, arg, None)
}

/// `to_lua` for a value worked out when the store's clock read `at` (an
/// event's arguments): a handle to an item removed since reaches nothing,
/// even once a new item has taken its id
pub fn to_lua_at(lua: &Lua, arg: Arg, at: Option<Life>) -> mlua::Result<Value> {
    Ok(match arg {
        Arg::Nil => Value::Nil,
        Arg::Bool(b) => Value::Boolean(b),
        Arg::Int(n) => Value::Integer(n),
        Arg::Text(text) => Value::String(lua.create_string(text)?),
        Arg::Todo(id) => {
            let life = with_app(lua, |app| life(app.store.todo_life(id), at))?;
            Value::UserData(lua.create_userdata(TodoHandle { id, life })?)
        }
        Arg::Workspace(id) => {
            let life = with_app(lua, |app| life(app.store.workspace_life(id), at))?;
            Value::UserData(lua.create_userdata(WorkspaceHandle { id, life })?)
        }
        Arg::List(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for item in items {
                table.raw_push(to_lua_at(lua, item, at)?)?;
            }
            Value::Table(table)
        }
        Arg::Record(fields) => {
            let table = lua.create_table_with_capacity(0, fields.len())?;
            for (name, value) in fields {
                table.raw_set(name, to_lua_at(lua, value, at)?)?;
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

/// Whether a handle's item is still there
fn is_live(lua: &Lua, live: impl FnOnce(&Store) -> bool) -> mlua::Result<bool> {
    with_app(lua, |app| live(&app.store))
}

/// Runs a method's change only while its item is there: a method on a
/// removed item does nothing and returns `nil`
fn change_live<R>(
    lua: &Lua,
    live: impl FnOnce(&Store) -> bool,
    f: impl FnOnce(&mut App) -> Result<R, String>,
) -> mlua::Result<Option<R>> {
    change(lua, |app| {
        if live(&app.store) {
            f(app).map(Some)
        } else {
            Ok(None)
        }
    })
}

impl UserData for TodoHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| {
            read_field(lua, "todo", &key, TODO_FIELDS, |app| {
                if this.live(&app.store) {
                    todo_field(app, this.id, &key)
                } else {
                    TODO_FIELDS.contains(&key.as_str()).then_some(Arg::Nil)
                }
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<TodoHandle>().is_ok_and(|o| *o == *this))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("todo {}", this.id))
        });

        methods.add_method("toggle_complete", |lua, this, ()| {
            let this = *this;
            change_live(
                lua,
                |s| this.live(s),
                |app| {
                    let pending = app.store.todo(this.id).is_some_and(|t| t.pending);
                    app.set_todo_field(this.id, TodoField::Pending(!pending))
                        .map(|_| ())
                },
            )
            .map(|_| ())
        });
        methods.add_method("set", |lua, this, spec: Table| {
            let this = *this;
            if !is_live(lua, |s| this.live(s))? {
                return Ok(());
            }
            let now = with_app(lua, App::now)?;
            let fields = todo_fields(lua, &spec, now, false)?;
            change_live(
                lua,
                |s| this.live(s),
                |app| {
                    for field in fields {
                        app.set_todo_field(this.id, field)?;
                    }
                    Ok(())
                },
            )
            .map(|_| ())
        });
        methods.add_method("add_todo", |lua, this, spec: Value| {
            let this = *this;
            add_todo(lua, TodoParent::Todo(this.id), |s| this.live(s), spec)
        });
        methods.add_method("remove", |lua, this, ()| {
            let this = *this;
            change_live(
                lua,
                |s| this.live(s),
                |app| app.remove(Node::Todo(this.id)).map(|_| ()),
            )
            .map(|_| ())
        });
    }
}

impl UserData for WorkspaceHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| {
            read_field(lua, "workspace", &key, WORKSPACE_FIELDS, |app| {
                if this.live(&app.store) {
                    workspace_field(app, this.id, &key)
                } else {
                    WORKSPACE_FIELDS.contains(&key.as_str()).then_some(Arg::Nil)
                }
            })
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<WorkspaceHandle>().is_ok_and(|o| *o == *this))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("workspace {}", this.id))
        });

        methods.add_method("set", |lua, this, spec: Table| {
            let this = *this;
            if !is_live(lua, |s| this.live(s))? {
                return Ok(());
            }
            let description = workspace_spec(lua, Value::Table(spec))?;
            change_live(
                lua,
                |s| this.live(s),
                |app| match description {
                    Some(text) => app.set_workspace_description(this.id, &text),
                    None => Ok(()),
                },
            )
            .map(|_| ())
        });
        methods.add_method("add_todo", |lua, this, spec: Value| {
            let this = *this;
            add_todo(lua, TodoParent::Workspace(this.id), |s| this.live(s), spec)
        });
        methods.add_method("add_workspace", |lua, this, spec: Value| {
            let this = *this;
            if !is_live(lua, |s| this.live(s))? {
                return Ok(None);
            }
            let description = workspace_spec(lua, spec)?;
            change_live(
                lua,
                |s| this.live(s),
                |app| {
                    // like a key: added empty, then the description set
                    let id = app.add_workspace(Some(this.id))?;
                    if let Some(text) = description {
                        app.set_workspace_description(id, &text)?;
                    }
                    Ok(WorkspaceHandle::new(&app.store, id))
                },
            )
        });
        methods.add_method("remove", |lua, this, ()| {
            let this = *this;
            change_live(
                lua,
                |s| this.live(s),
                |app| app.remove(Node::Workspace(this.id)).map(|_| ()),
            )
            .map(|_| ())
        });
    }
}

/// `add_todo{description = ..., due = ...}` (or just a description): a new
/// last child of a parent that's still there (`live`; else `nil`), added
/// like a key adds one, then its fields set as `set` would, so the same
/// events fire as adding it with keys and typing them in
fn add_todo(
    lua: &Lua,
    parent: TodoParent,
    live: impl Fn(&Store) -> bool,
    spec: Value,
) -> mlua::Result<Option<TodoHandle>> {
    if !is_live(lua, &live)? {
        return Ok(None);
    }
    let now = with_app(lua, App::now)?;
    let fields = match spec {
        Value::String(text) => vec![TodoField::Description(text.to_str()?.to_string())],
        Value::Table(table) => todo_fields(lua, &table, now, true)?,
        Value::Nil => Vec::new(),
        other => return Err(raise(lua, expected_spec(&other))),
    };
    change_live(lua, live, |app| {
        let id = app.add_todo(parent)?;
        for field in fields {
            app.set_todo_field(id, field)?;
        }
        Ok(TodoHandle::new(&app.store, id))
    })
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
        let column = match key.parse::<TodoColumn>().ok() {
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
pub fn workspace_handle(value: &Value) -> Option<WorkspaceHandle> {
    let Value::UserData(data) = value else {
        return None;
    };
    data.borrow::<WorkspaceHandle>().ok().map(|w| *w)
}
