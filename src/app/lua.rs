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

use std::collections::HashMap;
use std::time::Duration;

use chrono::NaiveDateTime;
use mlua::{Function, MultiValue, Value};

use super::{App, Mode};
use crate::bar::{External, LuaWidget, Source, WidgetKind};
use crate::lua::{self, Arg, Event, error_message, lend, to_markup, toml_to_lua};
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

/// A Lua widget's schedule and last error, by its index in `App::bar`
#[derive(Debug, Default)]
pub struct WidgetRuns(HashMap<usize, WidgetRun>);

#[derive(Debug, Default)]
struct WidgetRun {
    /// It has run once (at startup)
    started: bool,
    /// When `every` runs it next
    next: Option<NaiveDateTime>,
    /// The last error notified, so one repeating every run shows once
    last_error: Option<String>,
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
        self.notify_drawing_errors();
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
        let (funcs, args, at): (Vec<Function>, Vec<Arg>, Option<Life>) = match call {
            LuaCall::Event(event) => {
                let handlers = script.handlers(event.name);
                // widgets showing something this event changes catch up after
                // its handlers
                self.queue_widgets_on(event.name);
                (handlers, event.args, Some(event.at))
            }
            LuaCall::Widget { index } => return self.run_widget(lua, index),
            LuaCall::Action { name, args } => match script.action(&name) {
                Some(func) => (vec![func], args.into_iter().map(Arg::Text).collect(), None),
                None => return,
            },
            LuaCall::Job { id, ok, output } => match script.take_job(id) {
                Some(func) => (vec![func], vec![Arg::Bool(ok), Arg::Text(output)], None),
                None => return,
            },
        };
        for func in funcs {
            if let Err(error) = self.call_function_at(lua, &func, args.clone(), at) {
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
        self.call_function_at(lua, func, args, None)
    }

    /// `call_function` with arguments worked out when the store's clock
    /// read `at` (see `lua::to_lua_at`)
    fn call_function_at(
        &mut self,
        lua: &mlua::Lua,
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

    /// How soon the next timer or Lua widget is due
    pub(super) fn lua_wake(&self) -> Option<Duration> {
        let now = self.ticker_now();
        let timer = self.lua.as_ref()?.next_timer(now);
        let widget = self
            .widget_runs
            .0
            .values()
            .filter_map(|run| run.next)
            .min()
            .map(|next| (next - now).to_std().unwrap_or_default());
        timer.into_iter().chain(widget).min()
    }

    /// Notifies the errors of formatters and the dashboard, which ran while
    /// drawing and couldn't
    fn notify_drawing_errors(&mut self) {
        let errors = self
            .lua
            .as_ref()
            .map(|s| s.take_drawing_errors())
            .unwrap_or_default();
        for message in errors {
            self.notify(Level::Error, message);
        }
    }

    /// The bar's Lua widgets, with their indexes
    fn lua_widgets(&self) -> Vec<(usize, LuaWidget)> {
        self.bar
            .iter()
            .enumerate()
            .filter_map(|(index, widget)| match &widget.kind {
                WidgetKind::External(External {
                    source: Source::Lua { widget, .. },
                    ..
                }) => Some((index, widget.clone())),
                _ => None,
            })
            .collect()
    }

    fn queue_widget(&mut self, index: usize) {
        let call = LuaCall::Widget { index };
        if !self.lua_queue.contains(&call) {
            self.lua_queue.push_back(call);
        }
    }

    /// Queues the Lua widgets that haven't run yet, and those whose `every`
    /// has come round
    ///
    /// Like `dooit.every`: a clock set back doesn't hold a widget up for
    /// longer than its interval, and one that fell behind runs once.
    fn queue_due_widgets(&mut self) {
        let now = self.ticker_now();
        for (index, widget) in self.lua_widgets() {
            let run = self.widget_runs.0.entry(index).or_default();
            if let (Some(every), Some(next)) = (widget.every, run.next)
                && next - now > every
            {
                run.next = Some(now + every);
            }
            let due = !run.started || run.next.is_some_and(|next| now >= next);
            if due {
                run.started = true;
                run.next = widget.every.map(|every| now + every);
                self.queue_widget(index);
            }
        }
    }

    /// Queues the Lua widgets listening to `event`
    fn queue_widgets_on(&mut self, event: &str) {
        for (index, widget) in self.lua_widgets() {
            if widget.on.contains(&event) {
                self.queue_widget(index);
            }
        }
    }

    /// Queues the Lua widgets with neither events nor an interval, which
    /// catch up after every key press
    pub(super) fn queue_key_widgets(&mut self) {
        if self.lua.is_none() {
            return;
        }
        for (index, widget) in self.lua_widgets() {
            if widget.on_keys() {
                self.queue_widget(index);
            }
        }
    }

    /// Runs a Lua widget's function with its entry's options and stores its
    /// text in the widget; an error clears the text and is notified when it
    /// differs from the widget's last one
    fn run_widget(&mut self, lua: &mlua::Lua, index: usize) {
        let Some(WidgetKind::External(External {
            source: Source::Lua { widget, options },
            ..
        })) = self.bar.get(index).map(|w| &w.kind)
        else {
            return;
        };
        let name = widget.name.clone();
        let options = toml::Value::Table(options.clone());
        let Some(func) = self.lua.as_ref().and_then(|s| s.widget_function(&name)) else {
            return;
        };
        let result = lend(lua, self, |lua| {
            func.call::<Value>(toml_to_lua(lua, &options)?)
        })
        .map_err(|e| error_message(&e))
        .and_then(to_markup);

        let run = self.widget_runs.0.entry(index).or_default();
        let (text, report) = match result {
            Ok(text) => {
                run.last_error = None;
                (text.unwrap_or_default(), None)
            }
            Err(message) => {
                let message = format!("the {name} widget failed: {message}");
                let changed = run.last_error.as_ref() != Some(&message);
                run.last_error = Some(message.clone());
                (Markup::default(), changed.then_some(message))
            }
        };
        if let Some(WidgetKind::External(external)) = self.bar.get_mut(index).map(|w| &mut w.kind) {
            external.text = text;
        }
        if let Some(message) = report {
            self.notify(Level::Error, message);
        }
    }
}
