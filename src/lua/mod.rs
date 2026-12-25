//! `config.lua`: the Lua side of the config
//!
//! One Lua 5.4 state (`Script`, on `App::lua`) on the UI thread, loaded after
//! `config.toml`. It gets the `dooit` table (`api`) with the live item
//! handles (`handles`).
//!
//! # How Lua reaches the app
//!
//! Functions registered with Lua (`dooit.*`, handle fields and methods) need
//! the app, while the app calls Lua from its own `&mut self` methods. So:
//!
//! - App code never calls Lua directly. It queues the call
//!   (`App::lua_queue`: events, Lua actions, `dooit.run` callbacks) and
//!   `App::run_lua` runs the queue at the end of `handle_key`,
//!   `handle_paste` and `tick`, when nothing else holds the app.
//! - Each call lends the app to Lua with `lend`: inside `Lua::scope` the
//!   `&mut App` becomes scoped userdata in the registry (`APP_KEY`), and Rust
//!   callbacks get it back with `with_app` (reading) or `with_app_mut`
//!   (changing). When the scope ends the userdata is dead, so Lua can't keep
//!   the reference. A callback borrows the app only while it runs Rust code,
//!   never while Lua runs, so the borrows never overlap.
//! - Changes from Lua go through the same `App` methods as keys, which queue
//!   their events; `run_lua` keeps draining the queue (at most `MAX_ROUNDS`
//!   rounds, so handlers that set each other off stop).
//! - What Lua registers (handlers, timers, actions, `dooit.run` callbacks,
//!   widgets, formatters, the dashboard) lives in the Lua state's app data
//!   (`Hooks`), not on `App`.
//! - Code that only has `&App` (drawing: formatters and the dashboard, see
//!   `drawing`) lends it with `lend_ref`: reads work, change methods raise an
//!   error. Such code can't notify either, so its errors wait in `Hooks`
//!   until `run_lua` (on the next tick) shows them.
//! - Bar widgets don't run while drawing: `run_lua` calls their functions
//!   (at startup, on their events, every so often, or after key presses)
//!   and stores the text in the widget, so drawing stays cheap and has no
//!   side effects.
//!
//! Errors never stop dooit: a load error is a startup problem, a callback
//! error an error notification. A call running longer than
//! `TIME_LIMIT` (see `Script::set_time_limit`; `DRAW_TIME_LIMIT` while
//! drawing) is stopped with an error.

mod api;
pub mod drawing;
pub mod events;
mod handles;
pub mod styled;
pub mod values;

pub use drawing::FORMATTERS;
pub use events::{EVENTS, Event};
pub use handles::{
    SETTABLE as SETTABLE_FIELDS, TodoHandle, WorkspaceHandle, to_lua, to_lua_at, toml_to_lua,
};
pub use styled::{Styled, to_markup};
pub use values::Arg;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{NaiveDateTime, TimeDelta};
use mlua::{AnyUserData, Function, HookTriggers, Lua, VmState};

use crate::app::App;
use crate::bar::LuaWidget;
use crate::notify::Notice;

/// Where the lent app sits in the Lua registry during a call
const APP_KEY: &str = "dooit.app";

/// How long one Lua call may run before it's stopped
pub const TIME_LIMIT: Duration = Duration::from_secs(5);

/// How long one call made while drawing (a formatter, the dashboard) may
/// run: the screen waits for it
pub const DRAW_TIME_LIMIT: Duration = Duration::from_secs(1);

/// The error of a call stopped by the time limit
pub const TOO_LONG: &str = "took too long, so dooit stopped it";

/// How often (in Lua instructions) a running call checks the time limit
const CHECK_EVERY: u32 = 10_000;

/// `config.lua`'s text and the name its messages use
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaSource {
    /// The file name (`config.lua`), as error messages show it
    pub name: String,
    pub text: String,
}

impl LuaSource {
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        LuaSource {
            name: name.into(),
            text: text.into(),
        }
    }

    /// The file at `path`, `Ok(None)` when there's none
    pub fn read(path: &Path) -> Result<Option<Self>, String> {
        if !path.exists() {
            return Ok(None);
        }
        let name = path
            .file_name()
            .map_or_else(|| "config.lua".into(), |n| n.to_string_lossy().into_owned());
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Some(LuaSource { name, text })),
            Err(error) => Err(format!("could not read the file: {error}")),
        }
    }
}

/// What Lua registered, kept in the Lua state's app data
#[derive(Default)]
pub(crate) struct Hooks {
    /// `dooit.on`, in the order they were added
    handlers: Vec<(&'static str, Function)>,
    timers: Vec<Timer>,
    actions: Vec<LuaAction>,
    /// `dooit.run` callbacks waiting for their command
    jobs: HashMap<u64, Function>,
    next_job: u64,
    /// `dooit.widget`, by name
    widgets: Vec<WidgetFunction>,
    /// `dooit.formatter`, by key (one of `FORMATTERS`)
    formatters: HashMap<&'static str, Function>,
    /// `dooit.dashboard`
    dashboard: Option<Function>,
    /// Errors from calls made while drawing, waiting to be notified
    drawing_errors: Vec<String>,
    /// Every drawing error notified so far: each is shown once, not on
    /// every draw
    reported: HashSet<String>,
}

/// `dooit.widget(name, fn, opts)`
struct WidgetFunction {
    widget: LuaWidget,
    func: Function,
}

/// `dooit.every(secs, fn)`
struct Timer {
    every: TimeDelta,
    next: NaiveDateTime,
    func: Function,
    /// The last error notified, so an error repeating every turn shows once
    last_error: Option<String>,
}

/// `dooit.action(name, fn, help)`
struct LuaAction {
    name: String,
    help: Option<String>,
    func: Function,
}

/// The time limit of the running call
struct Deadline {
    limit: Duration,
    /// When the running call has to stop; `None` between calls
    at: Option<Instant>,
}

/// The Lua state and what it registered
pub struct Script {
    lua: Lua,
}

impl Script {
    /// A fresh state with the standard library and the `dooit` table
    ///
    /// Every standard library but `debug`, which mlua only offers unsafely
    /// (it can break the guarantees handles rely on).
    pub fn new() -> mlua::Result<Self> {
        let lua = Lua::new();
        lua.set_app_data(Hooks::default());
        lua.set_app_data(Deadline {
            limit: TIME_LIMIT,
            at: None,
        });
        lua.set_hook(
            HookTriggers::new().every_nth_instruction(CHECK_EVERY),
            |lua, _| {
                let late = lua
                    .app_data_ref::<Deadline>()
                    .and_then(|d| d.at)
                    .is_some_and(|deadline| Instant::now() > deadline);
                if late {
                    Err(mlua::Error::runtime(TOO_LONG))
                } else {
                    Ok(VmState::Continue)
                }
            },
        )?;
        api::install(&lua)?;
        Ok(Script { lua })
    }

    /// A handle on the state, to call into it while the app is lent
    pub(crate) fn lua(&self) -> Lua {
        self.lua.clone()
    }

    fn hooks(&self) -> mlua::AppDataRef<'_, Hooks> {
        self.lua.app_data_ref::<Hooks>().expect("hooks are set up")
    }

    fn hooks_mut(&self) -> mlua::AppDataRefMut<'_, Hooks> {
        self.lua.app_data_mut::<Hooks>().expect("hooks are set up")
    }

    /// The names of the actions `dooit.action` defined, in order
    pub fn action_names(&self) -> Vec<String> {
        self.hooks()
            .actions
            .iter()
            .map(|a| a.name.clone())
            .collect()
    }

    /// A Lua action's help text: `Some(None)` when it has none, `None` when
    /// there's no such action
    pub fn action_help(&self, name: &str) -> Option<Option<String>> {
        let hooks = self.hooks();
        let action = hooks.actions.iter().find(|a| a.name == name)?;
        Some(action.help.clone())
    }

    pub(crate) fn action(&self, name: &str) -> Option<Function> {
        let hooks = self.hooks();
        let action = hooks.actions.iter().find(|a| a.name == name)?;
        Some(action.func.clone())
    }

    /// The handlers of an event, in the order they were added
    pub(crate) fn handlers(&self, event: &str) -> Vec<Function> {
        let hooks = self.hooks();
        let found = hooks.handlers.iter().filter(|(name, _)| *name == event);
        found.map(|(_, f)| f.clone()).collect()
    }

    /// The timers due at `now`, each moved on to its next time
    ///
    /// A clock set back doesn't hold a timer up for longer than its interval;
    /// a timer that fell behind runs once, not once per missed turn.
    pub(crate) fn due_timers(&self, now: NaiveDateTime) -> Vec<(usize, Function)> {
        let mut hooks = self.hooks_mut();
        let mut due = Vec::new();
        for (index, timer) in hooks.timers.iter_mut().enumerate() {
            if timer.next - now > timer.every {
                timer.next = now + timer.every;
            }
            if now >= timer.next {
                timer.next = now + timer.every;
                due.push((index, timer.func.clone()));
            }
        }
        due
    }

    /// The soonest a timer is due, from `now`
    pub(crate) fn next_timer(&self, now: NaiveDateTime) -> Option<Duration> {
        let hooks = self.hooks();
        let next = hooks.timers.iter().map(|t| t.next).min()?;
        Some((next - now).to_std().unwrap_or_default())
    }

    /// Records how a timer's call went; whether to notify its error (only
    /// when it differs from the last one)
    pub(crate) fn timer_result(&self, index: usize, error: Option<&str>) -> bool {
        let mut hooks = self.hooks_mut();
        let Some(timer) = hooks.timers.get_mut(index) else {
            return false;
        };
        let changed = timer.last_error.as_deref() != error;
        timer.last_error = error.map(String::from);
        changed && error.is_some()
    }

    /// The callback of a `dooit.run` command, taken out (it runs once)
    pub(crate) fn take_job(&self, id: u64) -> Option<Function> {
        self.hooks_mut().jobs.remove(&id)
    }

    /// The widget types `dooit.widget` defined, in order
    pub fn widgets(&self) -> Vec<LuaWidget> {
        let hooks = self.hooks();
        hooks.widgets.iter().map(|w| w.widget.clone()).collect()
    }

    pub(crate) fn widget_function(&self, name: &str) -> Option<Function> {
        let hooks = self.hooks();
        let widget = hooks.widgets.iter().find(|w| w.widget.name == name)?;
        Some(widget.func.clone())
    }

    /// The formatter for `key` (one of `FORMATTERS`), if one is defined
    pub(crate) fn formatter(&self, key: &str) -> Option<Function> {
        self.hooks().formatters.get(key).cloned()
    }

    pub(crate) fn dashboard(&self) -> Option<Function> {
        self.hooks().dashboard.clone()
    }

    /// Stops using a drawing hook that took too long: a formatter (by key) or
    /// the dashboard (`None`)
    pub(crate) fn drop_drawing_hook(&self, formatter: Option<&str>) {
        let mut hooks = self.hooks_mut();
        match formatter {
            Some(key) => {
                hooks.formatters.remove(key);
            }
            None => hooks.dashboard = None,
        }
    }

    /// Keeps an error from a call made while drawing, to be notified on the
    /// next tick; one notified before is dropped
    pub(crate) fn drawing_error(&self, message: String) {
        let mut hooks = self.hooks_mut();
        if hooks.reported.insert(message.clone()) {
            hooks.drawing_errors.push(message);
        }
    }

    /// The drawing errors not notified yet
    pub(crate) fn take_drawing_errors(&self) -> Vec<String> {
        std::mem::take(&mut self.hooks_mut().drawing_errors)
    }

    /// Changes how long one call may run (`TIME_LIMIT` by default)
    pub fn set_time_limit(&self, limit: Duration) {
        if let Some(mut deadline) = self.lua.app_data_mut::<Deadline>() {
            deadline.limit = limit;
        }
    }
}

/// Runs `f` with `app` lent to Lua (see the module docs); `f` makes the call
pub(crate) fn lend<R>(
    lua: &Lua,
    app: &mut App,
    f: impl FnOnce(&Lua) -> mlua::Result<R>,
) -> mlua::Result<R> {
    with_deadline(lua, || {
        lua.scope(|scope| {
            let lent = scope.create_any_userdata_ref_mut(app)?;
            lua.set_named_registry_value(APP_KEY, &lent)?;
            let result = f(lua);
            lua.unset_named_registry_value(APP_KEY)?;
            result
        })
    })
}

/// `lend` for code that only has `&App`, while drawing: handle reads work,
/// changes raise an error, and the time limit is at most `DRAW_TIME_LIMIT`
pub(crate) fn lend_ref<R>(
    lua: &Lua,
    app: &App,
    f: impl FnOnce(&Lua) -> mlua::Result<R>,
) -> mlua::Result<R> {
    with_deadline_at_most(lua, DRAW_TIME_LIMIT, || {
        lua.scope(|scope| {
            let lent = scope.create_any_userdata_ref(app)?;
            lua.set_named_registry_value(APP_KEY, &lent)?;
            let result = f(lua);
            lua.unset_named_registry_value(APP_KEY)?;
            result
        })
    })
}

/// Runs `f` with the time limit armed
fn with_deadline<R>(lua: &Lua, f: impl FnOnce() -> R) -> R {
    with_deadline_at_most(lua, Duration::MAX, f)
}

/// Runs `f` with the time limit armed, `most` at the longest
fn with_deadline_at_most<R>(lua: &Lua, most: Duration, f: impl FnOnce() -> R) -> R {
    if let Some(mut deadline) = lua.app_data_mut::<Deadline>() {
        deadline.at = Some(Instant::now() + deadline.limit.min(most));
    }
    let result = f();
    if let Some(mut deadline) = lua.app_data_mut::<Deadline>() {
        deadline.at = None;
    }
    result
}

fn lent_app(lua: &Lua) -> mlua::Result<AnyUserData> {
    lua.named_registry_value::<Option<AnyUserData>>(APP_KEY)?
        .ok_or_else(|| raise(lua, "dooit isn't reachable from here"))
}

/// Reads the lent app
pub(crate) fn with_app<R>(lua: &Lua, f: impl FnOnce(&App) -> R) -> mlua::Result<R> {
    lent_app(lua)?
        .borrow_scoped::<App, R>(f)
        .map_err(|_| raise(lua, "dooit isn't reachable from here"))
}

/// Changes the lent app; an error where it's only lent for reading
pub(crate) fn with_app_mut<R>(lua: &Lua, f: impl FnOnce(&mut App) -> R) -> mlua::Result<R> {
    lent_app(lua)?
        .borrow_mut_scoped::<App, R>(f)
        .map_err(|_| raise(lua, "items can't be changed from here"))
}

/// A Lua error saying where in the script it happened, like Lua's own
/// `error("...")` (`config.lua:3: unknown event 'startp'`)
pub(crate) fn raise(lua: &Lua, message: impl AsRef<str>) -> mlua::Error {
    let message = message.as_ref();
    // level 0 is the Rust function; the first Lua code above it that isn't
    // mlua's own (its `__index` wrapper for handle fields) is the caller
    let place = (1..8).find_map(|level| {
        lua.inspect_stack(level, |debug| {
            let line = debug.current_line()?;
            let source = debug.source().short_src?.into_owned();
            (!source.starts_with("__mlua")).then(|| format!("{source}:{line}: "))
        })
        .flatten()
    });
    mlua::Error::runtime(format!("{}{message}", place.unwrap_or_default()))
}

/// A Lua error as one line for a notification or the startup notice:
/// Lua's own message, without mlua's wrapping or the stack traceback
pub fn error_message(error: &mlua::Error) -> String {
    let text = match error {
        mlua::Error::CallbackError { cause, .. } => return error_message(cause),
        mlua::Error::WithContext { cause, .. } => return error_message(cause),
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        other => other.to_string(),
    };
    let first = text.lines().next().unwrap_or_default().trim();
    first
        .strip_prefix("runtime error: ")
        .unwrap_or(first)
        .to_string()
}

/// Runs `config.lua` in a new state put on `app.lua`; returns the problems
/// (a load error stops the script there, keeping what it set up before)
///
/// Call it after the TOML settings and before binding keys, which may name
/// Lua actions (`config::apply_with_lua` does it in order).
pub fn load(app: &mut App, source: &LuaSource) -> Vec<String> {
    let script = match Script::new() {
        Ok(script) => script,
        Err(error) => return vec![format!("couldn't start Lua: {}", error_message(&error))],
    };
    let lua = script.lua();
    app.lua = Some(script);
    let chunk_name = format!("@{}", source.name);
    let result = lend(&lua, app, |lua| {
        lua.load(&source.text).set_name(chunk_name).exec()
    });
    match result {
        Ok(()) => Vec::new(),
        Err(error) => vec![error_message(&error)],
    }
}

/// Evaluates `code` (an expression or statements) in the app's Lua state
/// with the app lent, then runs the Lua calls it set off; the first value
/// as Lua's `tostring` gives it. For tests and debugging.
pub fn eval(app: &mut App, code: &str) -> Result<String, String> {
    let lua = app.lua.as_ref().ok_or("there's no config.lua")?.lua();
    let result = lend(&lua, app, |lua| {
        let value: mlua::Value = lua.load(code).set_name("=eval").eval()?;
        lua.globals()
            .get::<Function>("tostring")?
            .call::<String>(value)
    });
    app.run_lua();
    result.map_err(|e| error_message(&e))
}

/// The startup problem for a Python `config.py` with no `config.lua` (dooit
/// v4 doesn't read Python)
pub fn config_py_problem(config_dir: &Path, lua_file: &Path) -> Option<String> {
    let python = config_dir.join("config.py");
    (python.exists() && !lua_file.exists()).then(|| {
        "config.py isn't read by dooit v4; write it as config.toml and config.lua instead \
         (migration guide: https://dooit-org.github.io/dooit/extra/migrating_to_v4)"
            .to_string()
    })
}

/// The startup notice for problems in several files: `(file name, messages)`
/// in order, files without problems left out
pub fn startup_notice(files: &[(&str, Vec<String>)]) -> Option<Notice> {
    let files: Vec<&(&str, Vec<String>)> = files.iter().filter(|(_, m)| !m.is_empty()).collect();
    let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    let title = match names.as_slice() {
        [] => return None,
        [one] => format!("Problems in {one}"),
        [rest @ .., last] => format!("Problems in {} and {last}", rest.join(", ")),
    };
    let messages = files.iter().flat_map(|(_, m)| m.iter().cloned()).collect();
    Some(Notice { title, messages })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn app_with_lua() -> App {
        let mut app = App::new(Store::open_in_memory().unwrap());
        app.store.add_workspace(None, "Work").unwrap();
        assert!(load(&mut app, &LuaSource::new("config.lua", "")).is_empty());
        app
    }

    fn run(lua: &Lua, code: &str) -> mlua::Result<String> {
        lua.load(code).set_name("=test").eval::<String>()
    }

    #[test]
    fn read_only_lending_reads_but_doesnt_change() {
        let app = app_with_lua();
        let lua = app.lua.as_ref().unwrap().lua();
        let read = lend_ref(&lua, &app, |lua| {
            run(lua, "return dooit.workspaces()[1].description")
        });
        assert_eq!(read.unwrap(), "Work");
        let change = lend_ref(&lua, &app, |lua| {
            run(
                lua,
                "dooit.workspaces()[1]:set{description = 'x'} return ''",
            )
        });
        assert_eq!(
            error_message(&change.unwrap_err()),
            "test:1: items can't be changed from here"
        );
    }

    #[test]
    fn handles_need_a_lent_app() {
        let mut app = app_with_lua();
        let lua = app.lua.as_ref().unwrap().lua();
        let kept = lend(&lua, &mut app, |lua| {
            run(lua, "kept = dooit.workspaces()[1] return kept.description")
        });
        assert_eq!(kept.unwrap(), "Work");
        // a handle kept past the call can't reach the app any more
        let error = run(&lua, "return kept.description").unwrap_err();
        assert_eq!(
            error_message(&error),
            "test:1: dooit isn't reachable from here"
        );
    }

    #[test]
    fn notice_titles_name_every_file_with_problems() {
        assert_eq!(startup_notice(&[("config.toml", vec![])]), None);
        let notice = startup_notice(&[
            ("config.toml", vec!["a".into()]),
            ("config.lua", vec![]),
            ("config.py", vec!["b".into()]),
        ])
        .unwrap();
        assert_eq!(notice.title, "Problems in config.toml and config.py");
        assert_eq!(notice.messages, ["a", "b"]);
        let notice = startup_notice(&[("config.lua", vec!["c".into()])]).unwrap();
        assert_eq!(notice.title, "Problems in config.lua");
    }

    #[test]
    fn config_py_warns_only_without_config_lua() {
        let dir = tempfile::tempdir().unwrap();
        let lua = dir.path().join("config.lua");
        assert_eq!(config_py_problem(dir.path(), &lua), None);
        std::fs::write(dir.path().join("config.py"), "").unwrap();
        let message = config_py_problem(dir.path(), &lua).unwrap();
        assert!(message.contains("migrating_to_v4"), "{message}");
        std::fs::write(&lua, "").unwrap();
        assert_eq!(config_py_problem(dir.path(), &lua), None);
    }
}
