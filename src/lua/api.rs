//! The `dooit` table: what `config.lua` can call
//!
//! Registering (`on`, `every`, `action`, `widget`, `formatter`,
//! `dashboard`) writes to the state's `Hooks`; reading (`current_todo`,
//! `todos`, `mode`, `theme`, ...) and doing (`notify`, `run`) go through the
//! lent app. `styled` and `markup` make styled text (`styled`).

use chrono::TimeDelta;
use mlua::{Function, Lua, Table, Value};
use ratatui::style::Color;
use serde::Deserialize;

use super::drawing::FORMATTERS;
use super::events::EVENTS;
use super::handles::{self, Handle, to_lua};
use super::values::{Arg, all_todos};
use super::{LuaAction, Timer, from_lua, hooks, raise, styled, with_app, with_app_mut};
use crate::app::{Action, Job, RUN_ACTION};
use crate::bar::{LuaWidget, widget_types};
use crate::config::keys::UNBIND;
use crate::config::problems::unknown_message;
use crate::notify::Level;
use crate::schedule::Every;
use crate::store::{Node, Status};
use crate::theme::COLOR_NAMES;

/// The shortest interval `dooit.every` takes, so a timer can't keep the
/// event loop spinning
const SHORTEST_EVERY: f64 = 0.1;

/// Puts the `dooit` table in the globals
pub fn install(lua: &Lua) -> mlua::Result<()> {
    let dooit = lua.create_table()?;
    dooit.set("on", lua.create_function(on)?)?;
    dooit.set("every", lua.create_function(every)?)?;
    dooit.set("action", lua.create_function(action)?)?;
    dooit.set("widget", lua.create_function(widget)?)?;
    dooit.set("formatter", lua.create_function(formatter)?)?;
    dooit.set("dashboard", lua.create_function(dashboard)?)?;
    dooit.set("styled", lua.create_function(styled::styled)?)?;
    dooit.set("markup", lua.create_function(styled::markup)?)?;
    dooit.set("run", lua.create_function(run)?)?;
    dooit.set("notify", lua.create_function(notify)?)?;
    dooit.set("mode", lua.create_function(mode)?)?;
    dooit.set("theme", lua.create_function(theme)?)?;
    dooit.set("current_workspace", lua.create_function(current_workspace)?)?;
    dooit.set("current_todo", lua.create_function(current_todo)?)?;
    dooit.set("workspaces", lua.create_function(workspaces)?)?;
    dooit.set("todos", lua.create_function(todos)?)?;
    lua.globals().set("dooit", dooit)?;
    handles::install(lua)
}

/// One of `EVENTS`; `what` goes before the error
fn event(lua: &Lua, what: &str, name: &str) -> mlua::Result<&'static str> {
    let known = EVENTS.iter().find(|e| **e == name).copied();
    known.ok_or_else(|| {
        let message = unknown_message("event", name, EVENTS.iter().copied());
        raise(lua, format!("{what}{message}"))
    })
}

/// `dooit.on(event, fn)`
fn on(lua: &Lua, (name, func): (String, Function)) -> mlua::Result<()> {
    let name = event(lua, "", &name)?;
    hooks(lua).handlers.push((name, func));
    Ok(())
}

/// An interval in seconds, at least `SHORTEST_EVERY`; `what` names the
/// caller in errors
fn interval(lua: &Lua, what: &str, secs: f64) -> mlua::Result<TimeDelta> {
    if !secs.is_finite() || secs < SHORTEST_EVERY {
        let message = format!("{what} needs at least {SHORTEST_EVERY} seconds, got {secs}");
        return Err(raise(lua, message));
    }
    TimeDelta::try_milliseconds((secs * 1000.0).round() as i64)
        .ok_or_else(|| raise(lua, format!("{what}: {secs} seconds is too long")))
}

/// `dooit.every(secs, fn)`: first after `secs`, then every `secs`
fn every(lua: &Lua, (secs, func): (f64, Function)) -> mlua::Result<()> {
    let every = interval(lua, "dooit.every", secs)?;
    let now = with_app(lua, |app| app.ticker_now())?;
    hooks(lua).timers.push(Timer {
        every,
        next: Every {
            next: Some(now + every),
        },
        func,
        last_error: Default::default(),
    });
    Ok(())
}

/// `dooit.action(name, fn, help)`: bindable from `[keys]`; defining a name
/// again replaces it
fn action(lua: &Lua, (name, func, help): (String, Function, Option<String>)) -> mlua::Result<()> {
    if name.trim().is_empty() {
        return Err(raise(lua, "an action needs a name"));
    }
    if name.parse::<Action>().is_ok() || name == RUN_ACTION || name == UNBIND {
        let message = format!("'{name}' is a built-in action; pick another name");
        return Err(raise(lua, message));
    }
    let mut hooks = hooks(lua);
    hooks.actions.retain(|a| a.name != name);
    hooks.actions.push(LuaAction { name, help, func });
    Ok(())
}

/// `dooit.widget`'s options
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WidgetOptions {
    #[serde(default)]
    on: Vec<String>,
    every: Option<f64>,
}

/// `dooit.widget(name, fn, {on = {events}, every = secs})`: a bar widget
/// type for `[[bar]]`'s `type`; defining a name again replaces it
///
/// `fn(options)` gets the entry's own settings and returns its text (`nil`
/// for none). It runs once at startup, then after each event in `on` and
/// every `every` seconds; with neither, after every key press.
fn widget(lua: &Lua, (name, func, options): (String, Function, Value)) -> mlua::Result<()> {
    if name.trim().is_empty() {
        return Err(raise(lua, "a widget needs a name"));
    }
    if widget_types().any(|t| t == name) {
        let message = format!("'{name}' is a built-in widget type; pick another name");
        return Err(raise(lua, message));
    }
    let options: WidgetOptions = from_lua(lua, options)?;
    let on = options.on.iter().map(|e| event(lua, "on: ", e));
    let widget = LuaWidget {
        name,
        on: on.collect::<mlua::Result<_>>()?,
        every: options
            .every
            .map(|secs| interval(lua, "every", secs))
            .transpose()?,
    };
    let mut hooks = hooks(lua);
    hooks.widgets.retain(|(w, _)| w.name != widget.name);
    hooks.widgets.push((widget, func));
    Ok(())
}

/// `dooit.formatter("todo.due", fn)`: `fn(value, item)` formats that column
/// while drawing; `nil` falls through to the TOML formatting. Defining a key
/// again replaces it; `nil` for `fn` removes it.
fn formatter(lua: &Lua, (key, func): (String, Option<Function>)) -> mlua::Result<()> {
    if !FORMATTERS.contains(&key.as_str()) {
        let message = unknown_message("formatter", &key, FORMATTERS.iter().copied());
        return Err(raise(lua, message));
    }
    let mut hooks = hooks(lua);
    match func {
        Some(func) => hooks.formatters.insert(key, func),
        None => hooks.formatters.remove(&key),
    };
    Ok(())
}

/// `dooit.dashboard(fn)`: `fn(counts)` gives the dashboard's lines, run
/// every time it's drawn; `nil` (returned, or for `fn`) uses `[dashboard]`
fn dashboard(lua: &Lua, func: Option<Function>) -> mlua::Result<()> {
    hooks(lua).dashboard = func;
    Ok(())
}

/// `dooit.run(cmd, callback)`: in the background; `callback(ok, output)`
/// runs on the UI thread when it's done, with the trimmed output or the
/// error message. Without a callback a failure is notified.
fn run(lua: &Lua, (command, callback): (String, Option<Function>)) -> mlua::Result<()> {
    let id = match callback {
        Some(callback) => {
            let mut hooks = hooks(lua);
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
        app.runner.start(command, vars, job);
    })
}

/// `dooit.notify(message, level)`: level `"info"` (default), `"warning"`
/// or `"error"`
fn notify(lua: &Lua, (message, level): (String, Option<String>)) -> mlua::Result<()> {
    let level = match level {
        None => Level::Info,
        Some(name) => name.parse::<Level>().ok().ok_or_else(|| {
            let names = <Level as strum::VariantNames>::VARIANTS.iter().copied();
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
    let ids = with_app(lua, |app| {
        app.store.children(Node::Workspace(app.store.root()))
    })?;
    to_lua(
        lua,
        Arg::List(ids.into_iter().map(Arg::Workspace).collect()),
    )
}

/// `dooit.todos`'s filter
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    status: Option<Status>,
    workspace: Option<Handle>,
}

/// `dooit.todos{status = ..., workspace = ...}`: every todo at any depth,
/// in tree order; `workspace` keeps that workspace's own todos, `status`
/// those with it (`"pending"` includes overdue ones, like `is_pending`)
fn todos(lua: &Lua, filter: Value) -> mlua::Result<Value> {
    let filter: Filter = from_lua(lua, filter)?;
    if filter
        .workspace
        .is_some_and(|w| !matches!(w.node, Node::Workspace(_)))
    {
        return Err(raise(lua, "workspace: expected a workspace"));
    }
    let ids = with_app(lua, |app| {
        // a removed workspace has no todos
        let workspace = match filter.workspace {
            Some(handle) if !handle.live(&app.store) => return Vec::new(),
            other => other.map(|w| w.node.id()),
        };
        let now = app.now();
        all_todos(&app.store, workspace)
            .into_iter()
            .filter(|&id| {
                let Some(todo) = app.store.todo(id) else {
                    return false;
                };
                match filter.status {
                    Some(Status::Pending) => todo.pending,
                    Some(Status::Completed) => !todo.pending,
                    Some(Status::Overdue) => todo.status(now) == Status::Overdue,
                    None => true,
                }
            })
            .collect::<Vec<_>>()
    })?;
    to_lua(lua, Arg::List(ids.into_iter().map(Arg::Todo).collect()))
}
