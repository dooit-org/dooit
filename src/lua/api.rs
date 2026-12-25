//! The `dooit` table: what `config.lua` can call
//!
//! Registering (`on`, `every`, `action`) writes to the state's `Hooks`;
//! reading (`current_todo`, `todos`, `mode`, `theme`, ...) and doing
//! (`notify`, `run`) go through the lent app. Ticket 14 adds `widget`,
//! `formatter` and `dashboard` here.

use chrono::TimeDelta;
use mlua::{Function, Lua, Table, Value};
use ratatui::style::Color;

use super::events::EVENTS;
use super::handles::{to_lua, workspace_id};
use super::values::{Arg, all_todos};
use super::{Hooks, LuaAction, Timer, raise, with_app, with_app_mut};
use crate::app::{ACTIONS, Job, RUN_ACTION};
use crate::config::keys::UNBIND;
use crate::config::problems::unknown_message;
use crate::notify::Level;
use crate::store::Status;
use crate::theme::COLOR_NAMES;

/// The shortest interval `dooit.every` takes, so a timer can't keep the
/// event loop spinning
const SHORTEST_EVERY: f64 = 0.1;

const STATUSES: &[&str] = &["pending", "completed", "overdue"];

/// Puts the `dooit` table in the globals
pub fn install(lua: &Lua) -> mlua::Result<()> {
    let dooit = lua.create_table()?;
    dooit.set("on", lua.create_function(on)?)?;
    dooit.set("every", lua.create_function(every)?)?;
    dooit.set("action", lua.create_function(action)?)?;
    dooit.set("run", lua.create_function(run)?)?;
    dooit.set("notify", lua.create_function(notify)?)?;
    dooit.set("mode", lua.create_function(mode)?)?;
    dooit.set("theme", lua.create_function(theme)?)?;
    dooit.set("current_workspace", lua.create_function(current_workspace)?)?;
    dooit.set("current_todo", lua.create_function(current_todo)?)?;
    dooit.set("workspaces", lua.create_function(workspaces)?)?;
    dooit.set("todos", lua.create_function(todos)?)?;
    lua.globals().set("dooit", dooit)
}

fn hooks(lua: &Lua) -> mlua::Result<mlua::AppDataRefMut<'_, Hooks>> {
    lua.app_data_mut::<Hooks>()
        .ok_or_else(|| raise(lua, "dooit isn't set up"))
}

/// `dooit.on(event, fn)`
fn on(lua: &Lua, (event, func): (String, Function)) -> mlua::Result<()> {
    let Some(&name) = EVENTS.iter().find(|e| **e == event) else {
        let message = unknown_message("event", &event, EVENTS.iter().copied());
        return Err(raise(lua, message));
    };
    hooks(lua)?.handlers.push((name, func));
    Ok(())
}

/// `dooit.every(secs, fn)`: first after `secs`, then every `secs`
fn every(lua: &Lua, (secs, func): (f64, Function)) -> mlua::Result<()> {
    if !secs.is_finite() || secs < SHORTEST_EVERY {
        let message = format!("dooit.every needs at least {SHORTEST_EVERY} seconds, got {secs}");
        return Err(raise(lua, message));
    }
    let Some(every) = TimeDelta::try_milliseconds((secs * 1000.0).round() as i64) else {
        return Err(raise(
            lua,
            format!("dooit.every: {secs} seconds is too long"),
        ));
    };
    let now = with_app(lua, |app| app.ticker_now())?;
    hooks(lua)?.timers.push(Timer {
        every,
        next: now + every,
        func,
        last_error: None,
    });
    Ok(())
}

/// `dooit.action(name, fn, help)`: bindable from `[keys]`; defining a name
/// again replaces it
fn action(lua: &Lua, (name, func, help): (String, Function, Option<String>)) -> mlua::Result<()> {
    if name.trim().is_empty() {
        return Err(raise(lua, "an action needs a name"));
    }
    if ACTIONS.iter().any(|a| a.name == name) || name == RUN_ACTION || name == UNBIND {
        let message = format!("'{name}' is a built-in action; pick another name");
        return Err(raise(lua, message));
    }
    let mut hooks = hooks(lua)?;
    hooks.actions.retain(|a| a.name != name);
    hooks.actions.push(LuaAction { name, help, func });
    Ok(())
}

/// `dooit.run(cmd, callback)`: in the background; `callback(ok, output)`
/// runs on the UI thread when it's done, with the trimmed output or the
/// error message. Without a callback a failure is notified.
fn run(lua: &Lua, (command, callback): (String, Option<Function>)) -> mlua::Result<()> {
    let id = match callback {
        Some(callback) => {
            let mut hooks = hooks(lua)?;
            let id = hooks.next_job;
            hooks.next_job += 1;
            hooks.jobs.insert(id, callback);
            Some(id)
        }
        None => None,
    };
    with_app_mut(lua, |app| {
        let vars = app.command_vars();
        let job = Job::Lua {
            id,
            command: command.clone(),
        };
        app.commands.runner.start(command, vars, job);
    })
}

/// `dooit.notify(message, level)`: level `"info"` (default), `"warning"`
/// or `"error"`
fn notify(lua: &Lua, (message, level): (String, Option<String>)) -> mlua::Result<()> {
    let level = match level {
        None => Level::Info,
        Some(name) => Level::from_name(&name).ok_or_else(|| {
            let names = [Level::Info, Level::Warning, Level::Error].map(Level::name);
            raise(lua, unknown_message("level", &name, names))
        })?,
    };
    with_app_mut(lua, |app| app.notify(level, message))
}

/// `dooit.mode()`: `"NORMAL"`, `"INSERT"`, ...
fn mode(lua: &Lua, (): ()) -> mlua::Result<String> {
    with_app(lua, |app| app.mode.name().to_string())
}

/// `dooit.theme()`: the theme's colours by name, as `#RRGGBB`, and its
/// `name`
fn theme(lua: &Lua, (): ()) -> mlua::Result<Table> {
    let (name, colors) = with_app(lua, |app| {
        let colors: Vec<(&str, String)> = COLOR_NAMES
            .iter()
            .filter_map(|&c| Some((c, hex(app.theme.get(c)?))))
            .collect();
        (app.theme.name.clone(), colors)
    })?;
    let table = lua.create_table_from(colors)?;
    table.set("name", name)?;
    Ok(table)
}

fn hex(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
        other => other.to_string(),
    }
}

/// `dooit.current_workspace()`: the highlighted workspace, or `nil`
fn current_workspace(lua: &Lua, (): ()) -> mlua::Result<Value> {
    let id = with_app(lua, |app| app.current_workspace())?;
    to_lua(lua, id.map_or(Arg::Nil, Arg::Workspace))
}

/// `dooit.current_todo()`: the highlighted todo, or `nil`
fn current_todo(lua: &Lua, (): ()) -> mlua::Result<Value> {
    let id = with_app(lua, |app| app.current_todo())?;
    to_lua(lua, id.map_or(Arg::Nil, Arg::Todo))
}

/// `dooit.workspaces()`: the top-level workspaces
fn workspaces(lua: &Lua, (): ()) -> mlua::Result<Value> {
    let ids = with_app(lua, |app| app.store.child_workspaces(app.store.root()))?;
    to_lua(
        lua,
        Arg::List(ids.into_iter().map(Arg::Workspace).collect()),
    )
}

/// `dooit.todos{status = ..., workspace = ...}`: every todo at any depth,
/// in tree order; `workspace` keeps that workspace's own todos, `status`
/// those with it (`"pending"` includes overdue ones, like `is_pending`)
fn todos(lua: &Lua, filter: Option<Table>) -> mlua::Result<Value> {
    let mut status = None;
    let mut workspace = None;
    if let Some(filter) = filter {
        for pair in filter.pairs::<String, Value>() {
            let (key, value) = pair?;
            match key.as_str() {
                "status" => {
                    let name = value
                        .as_string()
                        .and_then(|s| s.to_str().ok().map(|s| s.to_string()));
                    match name.as_deref() {
                        Some(name) if STATUSES.contains(&name) => status = Some(name.to_string()),
                        Some(name) => {
                            let message = unknown_message("status", name, STATUSES.iter().copied());
                            return Err(raise(lua, message));
                        }
                        None => return Err(raise(lua, "status: expected text")),
                    }
                }
                "workspace" => match workspace_id(&value) {
                    Some(id) => workspace = Some(id),
                    None => return Err(raise(lua, "workspace: expected a workspace")),
                },
                other => {
                    let message = unknown_message("filter", other, ["status", "workspace"]);
                    return Err(raise(lua, message));
                }
            }
        }
    }
    let ids = with_app(lua, |app| {
        let now = app.now();
        all_todos(&app.store, workspace)
            .into_iter()
            .filter(|&id| {
                let Some(todo) = app.store.todo(id) else {
                    return false;
                };
                match status.as_deref() {
                    Some("pending") => todo.pending,
                    Some("completed") => !todo.pending,
                    Some(_) => todo.status(now) == Status::Overdue,
                    None => true,
                }
            })
            .collect::<Vec<_>>()
    })?;
    to_lua(lua, Arg::List(ids.into_iter().map(Arg::Todo).collect()))
}
