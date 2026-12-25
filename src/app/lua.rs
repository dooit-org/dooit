//! Running `config.lua`'s code from the app: events, Lua actions, timers and
//! `dooit.run` callbacks
//!
//! App code only queues calls (`fire`, Lua actions in `run_action`, finished
//! `dooit.run` commands); `run_lua` makes them, lending the app to Lua for
//! each one (`lua::lend`, see the `lua` module docs). Selection and mode
//! changes are noticed here too, by comparing with what was last seen, so
//! every way the cursor or mode can change fires its event.

use std::time::Duration;

use mlua::{Function, MultiValue};

use super::{App, Mode};
use crate::lua::{self, Arg, Event, error_message, lend};
use crate::notify::Level;
use crate::store::{FieldChange, Id};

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
}

/// What Lua last knew was highlighted, and the mode
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    workspace: Option<Id>,
    todo: Option<Id>,
    mode: Mode,
}

impl Default for Seen {
    fn default() -> Self {
        Seen {
            workspace: None,
            todo: None,
            mode: Mode::Normal,
        }
    }
}

impl App {
    /// Queues an event for Lua's handlers (nothing without a `config.lua`)
    pub fn fire(&mut self, event: Event) {
        if self.lua.is_some() {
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
            .is_some_and(|s| s.action_help(name).is_some())
    }

    /// The names of the actions `config.lua` defined
    pub fn lua_actions(&self) -> Vec<String> {
        self.lua
            .as_ref()
            .map_or_else(Vec::new, |s| s.action_names())
    }

    /// After the config is loaded: fires `startup`
    pub fn start(&mut self) {
        self.lua_seen = Seen {
            workspace: self.current_workspace(),
            todo: self.current_todo(),
            mode: self.mode,
        };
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
        let Some(lua) = self.lua.as_ref().map(|s| s.lua()) else {
            self.lua_queue.clear();
            return;
        };
        self.run_timers(&lua);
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

    /// Queues the events for a selection or mode that changed since Lua
    /// last saw it
    fn notice_changes(&mut self) {
        let now = Seen {
            workspace: self.current_workspace(),
            todo: self.current_todo(),
            mode: self.mode,
        };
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
    fn call(&mut self, lua: &mlua::Lua, call: LuaCall) {
        let Some(script) = &self.lua else {
            return;
        };
        let (funcs, args): (Vec<Function>, Vec<Arg>) = match call {
            LuaCall::Event(event) => (script.handlers(event.name), event.args),
            LuaCall::Action { name, args } => match script.action(&name) {
                Some(func) => (vec![func], args.into_iter().map(Arg::Text).collect()),
                None => return,
            },
            LuaCall::Job { id, ok, output } => match script.take_job(id) {
                Some(func) => (vec![func], vec![Arg::Bool(ok), Arg::Text(output)]),
                None => return,
            },
        };
        for func in funcs {
            if let Err(error) = self.call_function(lua, &func, args.clone()) {
                self.notify(Level::Error, error_message(&error));
            }
        }
    }

    fn call_function(
        &mut self,
        lua: &mlua::Lua,
        func: &Function,
        args: Vec<Arg>,
    ) -> mlua::Result<()> {
        lend(lua, self, |lua| {
            let args = args
                .into_iter()
                .map(|arg| lua::to_lua(lua, arg))
                .collect::<mlua::Result<MultiValue>>()?;
            func.call::<()>(args)
        })
    }

    /// Runs every `dooit.every` timer that's due; an error repeating every
    /// turn is notified once
    fn run_timers(&mut self, lua: &mlua::Lua) {
        let Some(script) = &self.lua else {
            return;
        };
        let due = script.due_timers(self.ticker_now());
        for (index, func) in due {
            let error = self
                .call_function(lua, &func, Vec::new())
                .err()
                .map(|e| error_message(&e));
            let report = self
                .lua
                .as_ref()
                .is_some_and(|s| s.timer_result(index, error.as_deref()));
            if let Some(message) = error.filter(|_| report) {
                self.notify(Level::Error, message);
            }
        }
    }

    /// How soon the next timer is due
    pub(super) fn lua_wake(&self) -> Option<Duration> {
        self.lua.as_ref()?.next_timer(self.ticker_now())
    }
}
