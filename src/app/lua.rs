//! Running `config.lua`'s code from the app: events, Lua actions, timers,
//! `dooit.run` callbacks and the bar's Lua widgets
//!
//! App code only queues calls (`fire`, Lua actions in `run_action`, finished
//! `dooit.run` commands, widgets due); `run_lua` makes them, lending the app
//! to Lua for each one (`lua::lend`, see the `lua` module docs). Selection
//! and mode changes are noticed here too, by comparing with what was last
//! seen, so every way the cursor or mode can change fires its event.
//!
//! A Lua widget's function runs here, never while drawing: once at startup
//! (the first `run_lua`), then after each of its `on` events and every
//! `every` seconds, or, with neither, after every key press. Its text is
//! stored in the widget (`External::text`) for the bar to show. Errors from
//! formatters and the dashboard, which run while drawing, are notified here
//! too.

use std::time::Duration;

use mlua::{Function, Lua, LuaSerdeExt, MultiValue, Value};
use serde::{Serialize, Serializer};

use super::{App, Mode};
use crate::bar::{External, LuaWidget, Source, WidgetKind};
use crate::lua::{self, Arg, Event, error_message, hooks, lend, to_markup};
use crate::markup::Markup;
use crate::notify::Level;
use crate::store::{FieldChange, Id, Life};

/// How many rounds of events `run_lua` runs in one go: handlers whose
/// changes keep firing each other are stopped there
pub const MAX_ROUNDS: usize = 20;

/// A Lua call waiting for `run_lua`
#[derive(Clone, Debug, PartialEq)]
pub enum LuaCall {
    /// Every handler of the event
    Event(Event),
    /// A Lua action bound to a key, with the binding's `args`
    Action { name: String, args: Vec<String> },
    /// A `dooit.run` callback: `(ok, output)`
    Job { id: u64, ok: bool, output: String },
    /// The function of the Lua widget at this index of `App::bar`
    Widget { index: usize },
}

/// What Lua last knew was highlighted, and the mode
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    workspace: Option<Id>,
    todo: Option<Id>,
    mode: Mode,
}

impl App {
    /// Queues an event for Lua's handlers (nothing without a `config.lua`)
    pub fn fire(&mut self, mut event: Event) {
        if self.lua.is_some() {
            event.at = self.store.clock();
            self.lua_queue.push_back(LuaCall::Event(event));
        }
    }

    /// Queues a "field changed" event for each change
    pub(super) fn fire_changes(&mut self, changes: &[FieldChange]) {
        if self.lua.is_none() {
            return;
        }
        let now = self.now();
        for change in changes {
            let event = Event::todo_changed(change, &self.store, now);
            self.fire(event);
        }
    }

    /// Whether `name` is an action `config.lua` defined
    pub fn is_lua_action(&self, name: &str) -> bool {
        self.lua
            .as_ref()
            .is_some_and(|lua| hooks(lua).action(name).is_some())
    }

    /// The names of the actions `config.lua` defined, in order
    pub fn lua_actions(&self) -> Vec<String> {
        let Some(lua) = &self.lua else {
            return Vec::new();
        };
        hooks(lua).actions.iter().map(|a| a.name.clone()).collect()
    }

    /// After the config is loaded: fires `startup`
    pub fn start(&mut self) {
        self.lua_seen = self.seen();
        self.fire(Event::startup());
        self.run_lua();
    }

    /// When dooit quits: fires `shutdown`
    pub fn shutdown(&mut self) {
        self.fire(Event::shutdown());
        self.run_lua();
    }

    /// Makes the queued Lua calls and runs the timers that are due
    ///
    /// Calls made by handlers (changing an item fires its event) are run in
    /// further rounds, up to `MAX_ROUNDS`. Errors become error notifications.
    pub fn run_lua(&mut self) {
        let Some(lua) = self.lua.clone() else {
            self.lua_queue.clear();
            return;
        };
        // formatters and the dashboard ran while drawing and couldn't notify
        let errors = std::mem::take(&mut hooks(&lua).drawing_errors);
        for message in errors {
            self.notify(Level::Error, message);
        }
        self.run_timers(&lua);
        self.queue_due_widgets();
        for _ in 0..MAX_ROUNDS {
            self.notice_changes();
            if self.lua_queue.is_empty() {
                return;
            }
            let calls: Vec<LuaCall> = self.lua_queue.drain(..).collect();
            for call in calls {
                self.call(&lua, call);
            }
        }
        self.notice_changes();
        if !self.lua_queue.is_empty() {
            self.lua_queue.clear();
            self.notify(
                Level::Error,
                "config.lua: event handlers kept setting each other off, so dooit stopped them",
            );
        }
    }

    fn seen(&self) -> Seen {
        Seen {
            workspace: self.current_workspace(),
            todo: self.current_todo(),
            mode: self.mode,
        }
    }

    /// Queues the events for a selection or mode that changed since Lua
    /// last saw it
    fn notice_changes(&mut self) {
        let now = self.seen();
        let seen = std::mem::replace(&mut self.lua_seen, now);
        if now.mode != seen.mode {
            self.fire(Event::mode_changed(seen.mode, now.mode));
        }
        if now.workspace != seen.workspace {
            self.fire(Event::workspace_selected(now.workspace));
        }
        if now.todo != seen.todo {
            self.fire(Event::todo_selected(now.todo));
        }
    }

    /// Makes one call: every handler of an event, each on its own (one
    /// failing doesn't stop the others), errors notified
    fn call(&mut self, lua: &Lua, call: LuaCall) {
        let (funcs, args, at): (Vec<Function>, Vec<Arg>, Option<Life>) = match call {
            LuaCall::Event(event) => {
                let hooks = hooks(lua);
                let handlers = hooks
                    .handlers
                    .iter()
                    .filter(|(name, _)| *name == event.name);
                let funcs = handlers.map(|(_, f)| f.clone()).collect();
                drop(hooks);
                // widgets showing something this event changes catch up after
                // its handlers
                self.queue_widgets(|_, _, widget| widget.on.contains(&event.name));
                (funcs, event.args, Some(event.at))
            }
            LuaCall::Widget { index } => return self.run_widget(lua, index),
            LuaCall::Action { name, args } => match hooks(lua).action(&name) {
                Some(a) => (
                    vec![a.func.clone()],
                    args.into_iter().map(Arg::Text).collect(),
                    None,
                ),
                None => return,
            },
            LuaCall::Job { id, ok, output } => match hooks(lua).jobs.remove(&id) {
                Some(func) => (vec![func], vec![Arg::Bool(ok), Arg::Text(output)], None),
                None => return,
            },
        };
        for func in funcs {
            if let Err(error) = self.call_function(lua, &func, args.clone(), at) {
                self.notify(Level::Error, error_message(&error));
            }
        }
    }

    /// Calls `func` with arguments worked out when the store's clock read
    /// `at` (see `lua::to_lua_at`)
    fn call_function(
        &mut self,
        lua: &Lua,
        func: &Function,
        args: Vec<Arg>,
        at: Option<Life>,
    ) -> mlua::Result<()> {
        lend(lua, self, |lua| {
            let args = args
                .into_iter()
                .map(|arg| lua::to_lua_at(lua, arg, at))
                .collect::<mlua::Result<MultiValue>>()?;
            func.call::<()>(args)
        })
    }

    /// Runs every `dooit.every` timer that's due; an error repeating every
    /// turn is notified once
    fn run_timers(&mut self, lua: &Lua) {
        let now = self.ticker_now();
        let due: Vec<(usize, Function)> = (hooks(lua).timers.iter_mut().enumerate())
            .filter_map(|(index, t)| t.next.due(now, t.every).then(|| (index, t.func.clone())))
            .collect();
        for (index, func) in due {
            let result = self.call_function(lua, &func, Vec::new(), None);
            let error = result.err().map(|e| error_message(&e));
            let report = (hooks(lua).timers.get_mut(index)).and_then(|t| t.last_error.check(error));
            if let Some(message) = report {
                self.notify(Level::Error, message);
            }
        }
    }

    /// How soon the next timer or bar widget is due
    pub(super) fn lua_wake(&self) -> Option<Duration> {
        let now = self.ticker_now();
        let timers: Vec<_> = hooks(self.lua.as_ref()?)
            .timers
            .iter()
            .map(|t| t.next.next)
            .collect();
        let widgets = self.widget_runs.values().map(|run| run.every.next);
        let next = timers.into_iter().chain(widgets).flatten().min()?;
        Some((next - now).to_std().unwrap_or_default())
    }

    /// Queues the bar's Lua widgets that `which` picks, by index
    fn queue_widgets(&mut self, mut which: impl FnMut(&mut App, usize, &LuaWidget) -> bool) {
        for index in 0..self.bar.len() {
            let WidgetKind::External(External {
                source: Source::Lua { widget, .. },
                ..
            }) = &self.bar[index].kind
            else {
                continue;
            };
            let (widget, call) = (widget.clone(), LuaCall::Widget { index });
            if which(self, index, &widget) && !self.lua_queue.contains(&call) {
                self.lua_queue.push_back(call);
            }
        }
    }

    /// Queues the Lua widgets that haven't run yet, and those whose `every`
    /// has come round
    fn queue_due_widgets(&mut self) {
        let now = self.ticker_now();
        self.queue_widgets(|app, index, widget| {
            let run = app.widget_runs.entry(index).or_default();
            match widget.every {
                Some(every) => run.every.due(now, every),
                None => !std::mem::replace(&mut run.started, true),
            }
        });
    }

    /// Queues the Lua widgets with neither events nor an interval, which
    /// catch up after every key press
    pub(super) fn queue_key_widgets(&mut self) {
        if self.lua.is_some() {
            self.queue_widgets(|_, _, widget| widget.on_keys());
        }
    }

    /// Runs a Lua widget's function with its entry's options and stores its
    /// text in the widget; an error clears the text and is notified when it
    /// differs from the widget's last one
    fn run_widget(&mut self, lua: &Lua, index: usize) {
        let Some(WidgetKind::External(External {
            source: Source::Lua { widget, options },
            ..
        })) = self.bar.get(index).map(|w| &w.kind)
        else {
            return;
        };
        let name = widget.name.clone();
        let options = toml::Value::Table(options.clone());
        let found = hooks(lua)
            .widgets
            .iter()
            .find(|(w, _)| w.name == name)
            .cloned();
        let Some((_, func)) = found else {
            return;
        };
        let result = lend(lua, self, |lua| {
            let no_metatable = mlua::serde::SerializeOptions::new().set_array_metatable(false);
            func.call::<Value>(lua.to_value_with(&Options(&options), no_metatable)?)
        })
        .map_err(|e| error_message(&e))
        .and_then(to_markup);

        let (text, error) = match result {
            Ok(text) => (text.unwrap_or_default(), None),
            Err(message) => (
                Markup::default(),
                Some(format!("the {name} widget failed: {message}")),
            ),
        };
        if let Some(WidgetKind::External(external)) = self.bar.get_mut(index).map(|w| &mut w.kind) {
            external.text = text;
        }
        let run = self.widget_runs.entry(index).or_default();
        if let Some(message) = run.last_error.check(error) {
            self.notify(Level::Error, message);
        }
    }
}

/// A Lua widget's TOML options as its function gets them: dates as text
struct Options<'a>(&'a toml::Value);

impl Serialize for Options<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            toml::Value::Datetime(date) => s.collect_str(date),
            toml::Value::Array(items) => s.collect_seq(items.iter().map(Options)),
            toml::Value::Table(table) => s.collect_map(table.iter().map(|(k, v)| (k, Options(v)))),
            other => other.serialize(s),
        }
    }
}
