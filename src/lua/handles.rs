//! Live, read-only handles to workspaces and todos
//!
//! A handle stores the item (`Node`) and its life (`store::Life`); every
//! field read looks the item up in the lent app (`values`), so it's always
//! current. A removed item reads `nil`, and so does a new item that took
//! its id: the life tells them apart. A misspelt field is an error with a
//! suggestion. Changes go only through methods, which use the same `App`
//! paths as keys: saved, events fired, redrawn. A method on a removed item
//! does nothing and returns `nil`, like its fields.
//!
//! Each kind has its own methods (a table in the registry per kind), so a
//! todo has no `add_workspace` and a workspace no `toggle_complete`.

use mlua::{AnyUserData, Function, Lua, MetaMethod, Table, UserData, UserDataMethods, Value};
use serde::{Deserialize, Serialize};

use super::values::{Arg, field, fields};
use super::{from_lua, raise, with_app, with_app_mut};
use crate::app::App;
use crate::config::problems::unknown_message;
use crate::edit::parse_todo_input;
use crate::format::TodoColumn;
use crate::store::{Life, Node, Store, TodoField, TodoParent};

/// A handle in Lua: the item, and its life when the handle was made
///
/// Serializable, so option tables can hold one (`dooit.todos{workspace = ws}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(expecting = "a workspace or a todo")]
pub struct Handle {
    pub node: Node,
    life: Life,
}

/// The life of a handle that reaches nothing: its item was already gone
const GONE: Life = Life::MAX;

impl Handle {
    /// A handle to the item there now; one made from something that
    /// happened when the store's clock read `at` (an event's arguments)
    /// reaches nothing once the id has been given up since, even when a new
    /// item has taken it
    fn new(store: &Store, node: Node, at: Option<Life>) -> Self {
        let life = store
            .life(node)
            .filter(|&life| at.is_none_or(|at| life <= at));
        Handle {
            node,
            life: life.unwrap_or(GONE),
        }
    }

    /// Whether the handle's item is still there
    pub fn live(&self, store: &Store) -> bool {
        store.life(self.node) == Some(self.life)
    }

    fn kind(&self) -> &'static str {
        match self.node {
            Node::Todo(_) => "todo",
            Node::Workspace(_) => "workspace",
        }
    }
}

/// Puts each kind's methods in the registry
pub fn install(lua: &Lua) -> mlua::Result<()> {
    let todo = lua.create_table_from([
        ("toggle_complete", lua.create_function(toggle_complete)?),
        ("set", lua.create_function(set_todo)?),
        ("add_todo", lua.create_function(add_todo)?),
        ("remove", lua.create_function(remove)?),
    ])?;
    let workspace = lua.create_table_from([
        ("set", lua.create_function(set_workspace)?),
        ("add_todo", lua.create_function(add_todo)?),
        ("add_workspace", lua.create_function(add_workspace)?),
        ("remove", lua.create_function(remove)?),
    ])?;
    lua.set_named_registry_value("dooit.todo", todo)?;
    lua.set_named_registry_value("dooit.workspace", workspace)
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
    let handle = |node| {
        let handle = with_app(lua, |app| Handle::new(&app.store, node, at))?;
        Ok::<_, mlua::Error>(Value::UserData(lua.create_ser_userdata(handle)?))
    };
    Ok(match arg {
        Arg::Nil => Value::Nil,
        Arg::Bool(b) => Value::Boolean(b),
        Arg::Int(n) => Value::Integer(n),
        Arg::Text(text) => Value::String(lua.create_string(text)?),
        Arg::Todo(id) => handle(Node::Todo(id))?,
        Arg::Workspace(id) => handle(Node::Workspace(id))?,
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

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| {
            let kind = this.kind();
            let methods: Table = lua.named_registry_value(&format!("dooit.{kind}"))?;
            if let Some(method) = methods.get::<Option<Function>>(key.as_str())? {
                return Ok(Value::Function(method));
            }
            let names = fields(this.node);
            let read = with_app(lua, |app| match this.live(&app.store) {
                true => field(app, this.node, &key),
                false => names.contains(&key.as_str()).then_some(Arg::Nil),
            })?;
            match read {
                Some(arg) => to_lua(lua, arg),
                None => {
                    let message = unknown_message("field", &key, names.iter().copied());
                    Err(raise(lua, format!("{kind}: {message}")))
                }
            }
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<Handle>().is_ok_and(|o| *o == *this))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("{} {}", this.kind(), this.node.id()))
        });
    }
}

/// The handle a method is called on
type This = mlua::UserDataRef<Handle>;

/// Whether a handle's item is still there
fn is_live(lua: &Lua, this: &Handle) -> mlua::Result<bool> {
    with_app(lua, |app| this.live(&app.store))
}

/// Runs a method's change while its item is there (`None`, nothing done,
/// once it's gone), turning its error into a Lua error
fn change<R>(
    lua: &Lua,
    this: &Handle,
    f: impl FnOnce(&mut App) -> Result<R, String>,
) -> mlua::Result<Option<R>> {
    with_app_mut(lua, |app| this.live(&app.store).then(|| f(app)).transpose())?
        .map_err(|message| raise(lua, message))
}

/// `todo:toggle_complete()`
fn toggle_complete(lua: &Lua, this: This) -> mlua::Result<()> {
    let id = this.node.id();
    change(lua, &this, |app| {
        let pending = app.store.todo(id).is_some_and(|t| t.pending);
        app.set_todo_field(id, TodoField::Pending(!pending))
            .map(drop)
    })?;
    Ok(())
}

/// `todo:set{...}`: every field checked before anything changes
fn set_todo(lua: &Lua, (this, spec): (This, Table)) -> mlua::Result<()> {
    if is_live(lua, &this)? {
        let fields = todo_fields(lua, spec, false)?;
        let id = this.node.id();
        change(lua, &this, |app| {
            fields
                .into_iter()
                .try_for_each(|field| app.set_todo_field(id, field).map(drop))
        })?;
    }
    Ok(())
}

/// `workspace:set{description = ...}`
fn set_workspace(lua: &Lua, (this, spec): (This, Table)) -> mlua::Result<()> {
    if is_live(lua, &this)?
        && let Some(text) = workspace_spec(lua, Value::Table(spec))?
    {
        change(lua, &this, |app| {
            app.set_workspace_description(this.node.id(), &text)
        })?;
    }
    Ok(())
}

/// `add_todo{description = ..., due = ...}` (or just a description): a new
/// last child of an item that's still there (else `nil`), added like a key
/// adds one, then its fields set as `set` would, so the same events fire as
/// adding it with keys and typing them in
fn add_todo(lua: &Lua, (this, spec): (This, Value)) -> mlua::Result<Value> {
    if !is_live(lua, &this)? {
        return Ok(Value::Nil);
    }
    let fields = match spec {
        Value::String(text) => vec![TodoField::Description(text.to_str()?.to_string())],
        Value::Table(table) => todo_fields(lua, table, true)?,
        Value::Nil => Vec::new(),
        other => return Err(raise(lua, expected_spec(&other))),
    };
    let parent = match this.node {
        Node::Todo(id) => TodoParent::Todo(id),
        Node::Workspace(id) => TodoParent::Workspace(id),
    };
    let id = change(lua, &this, |app| {
        let id = app.add_todo(parent)?;
        for field in fields {
            app.set_todo_field(id, field)?;
        }
        Ok(id)
    })?;
    to_lua(lua, id.map_or(Arg::Nil, Arg::Todo))
}

/// `workspace:add_workspace{description = ...}` (or just a description)
fn add_workspace(lua: &Lua, (this, spec): (This, Value)) -> mlua::Result<Value> {
    if !is_live(lua, &this)? {
        return Ok(Value::Nil);
    }
    let description = workspace_spec(lua, spec)?;
    let id = change(lua, &this, |app| {
        // like a key: added empty, then the description set
        let id = app.add_workspace(Some(this.node.id()))?;
        if let Some(text) = description {
            app.set_workspace_description(id, &text)?;
        }
        Ok(id)
    })?;
    to_lua(lua, id.map_or(Arg::Nil, Arg::Workspace))
}

/// `item:remove()`
fn remove(lua: &Lua, this: This) -> mlua::Result<()> {
    change(lua, &this, |app| app.remove(this.node).map(drop))?;
    Ok(())
}

fn expected_spec(value: &Value) -> String {
    format!(
        "expected a description or a table of fields, got {}",
        value.type_name()
    )
}

/// The fields `set` and `add_todo` take, in the order they're set (`due`
/// is in place before `recurrence` looks at it)
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TodoSpec {
    description: Option<Input>,
    due: Option<Input>,
    effort: Option<Input>,
    urgency: Option<Input>,
    recurrence: Option<Input>,
}

/// A todo field's value: text as the editor reads it, a whole number, or
/// `false` to clear `due` or `recurrence`
#[derive(Deserialize)]
#[serde(untagged, expecting = "expected text")]
enum Input {
    Text(String),
    Int(i64),
    Float(f64),
    Bool(bool),
}

/// A table of todo fields, each parsed like the editor parses typed text;
/// any bad field is an error before anything changes
fn todo_fields(lua: &Lua, spec: Table, adding: bool) -> mlua::Result<Vec<TodoField>> {
    if !adding && spec.contains_key("status")? {
        return Err(raise(
            lua,
            "status can't be set; use todo:toggle_complete()",
        ));
    }
    let spec: TodoSpec = from_lua(lua, Value::Table(spec))?;
    let now = with_app(lua, App::now)?;
    let given = [
        (TodoColumn::Description, spec.description),
        (TodoColumn::Due, spec.due),
        (TodoColumn::Effort, spec.effort),
        (TodoColumn::Urgency, spec.urgency),
        (TodoColumn::Recurrence, spec.recurrence),
    ];
    let mut fields = Vec::new();
    for (column, input) in given {
        let text = match input {
            None => continue,
            Some(Input::Text(text)) => text.trim().to_string(),
            Some(Input::Int(n)) => n.to_string(),
            Some(Input::Float(n)) if n.fract() == 0.0 && n.is_finite() => format!("{n:.0}"),
            Some(Input::Bool(false)) => String::new(),
            Some(_) => return Err(raise(lua, format!("{}: expected text", column.name()))),
        };
        match parse_todo_input(column, &text, now) {
            Ok(Some(field)) => fields.push(field),
            // the editor keeps the old value; a script gets told
            Ok(None) => return Err(raise(lua, format!("invalid due date '{text}'"))),
            Err(message) => return Err(raise(lua, message)),
        }
    }
    Ok(fields)
}

/// A workspace's `{description = ...}`
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceSpec {
    description: Option<String>,
}

/// A workspace's `{description = ...}` (or just the description)
fn workspace_spec(lua: &Lua, spec: Value) -> mlua::Result<Option<String>> {
    match spec {
        Value::Nil => Ok(None),
        Value::String(text) => Ok(Some(text.to_str()?.to_string())),
        Value::Table(_) => Ok(from_lua::<WorkspaceSpec>(lua, spec)?.description),
        other => Err(raise(lua, expected_spec(&other))),
    }
}
