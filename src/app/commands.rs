//! Shell commands from the config: `run` keys and `command` bar widgets
//!
//! Both run in the background (`shell::Runner`); `tick` collects what
//! finished and starts the bar commands that are due. A key's command
//! reports only a failure. A bar command shows the first line of its output
//! and reports a failure once per change of error, not on every refresh.
//!
//! The highlighted items reach commands as environment variables
//! (`command_vars`), never in the command text.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{NaiveDateTime, TimeDelta, Timelike};

use super::{App, Focus};
use crate::bar::{External, Source, WidgetKind};
use crate::markup::Markup;
use crate::notify::Level;
use crate::shell::{Outcome, Runner};
use crate::store::{Id, Todo};

/// The key map's action for a `run = "..."` key; its one argument is the
/// command. Not in `ACTIONS`, so `[keys]` can't name it as an action, and
/// `dooit.action` refuses the name too.
pub const RUN_ACTION: &str = "run";

/// How soon the event loop looks again while commands are running, so
/// their results show promptly
const RUNNING_WAKE: Duration = Duration::from_millis(50);

/// What a command ran for, so its outcome goes back to the right place
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// A `run` key
    Key { command: String },
    /// The bar's widget at `index`
    Widget { index: usize, command: String },
    /// `dooit.run(command, callback)`; `id` names the callback, if any
    Lua { id: Option<u64>, command: String },
}

/// A `command` widget's schedule and its last error
#[derive(Debug, Default)]
struct WidgetRun {
    /// When it runs next; `None` until its first run, which is right away
    next: Option<NaiveDateTime>,
    running: bool,
    /// The last error notified, so a failure that keeps happening is
    /// reported once
    last_error: Option<String>,
}

/// The app's shell commands: the runner and each bar command's state
#[derive(Default)]
pub struct Commands {
    pub runner: Runner<Job>,
    /// By the widget's index in `App::bar`
    widgets: HashMap<usize, WidgetRun>,
}

impl App {
    /// The environment variables a command gets, from what's highlighted
    ///
    /// `DOOIT_WORKSPACE` and `DOOIT_WORKSPACE_ID` are the highlighted
    /// workspace. `DOOIT_DESCRIPTION` and `DOOIT_ID` are the highlighted todo
    /// when the todo pane has focus, otherwise the workspace; the todo's
    /// `DOOIT_STATUS`, `DOOIT_URGENCY`, `DOOIT_EFFORT` and `DOOIT_DUE` are only
    /// set then. Ids read `Workspace_3`, `Todo_12` like Python's `uuid`.
    pub fn command_vars(&self) -> Vec<(String, String)> {
        let mut vars = Vec::new();
        let mut set = |name: &str, value: String| vars.push((name.to_string(), value));

        let workspace = self
            .current_workspace()
            .and_then(|id| self.store.workspace(id));
        let todo = match self.focus {
            Focus::Todos => self.current_todo().and_then(|id| self.store.todo(id)),
            Focus::Workspaces => None,
        };

        if let Some(workspace) = workspace {
            set("DOOIT_WORKSPACE", workspace.description.clone());
            set("DOOIT_WORKSPACE_ID", workspace_id(workspace.id));
        }
        match (todo, workspace) {
            (Some(todo), _) => {
                set("DOOIT_DESCRIPTION", todo.description.clone());
                set("DOOIT_ID", format!("Todo_{}", todo.id));
                set_todo_vars(&mut set, todo, self.now());
            }
            (None, Some(workspace)) => {
                set("DOOIT_DESCRIPTION", workspace.description.clone());
                set("DOOIT_ID", workspace_id(workspace.id));
            }
            (None, None) => {}
        }
        vars
    }

    /// Runs a `run` key's command in the background
    pub fn run_key_command(&mut self, command: &str) {
        let vars = self.command_vars();
        let job = Job::Key {
            command: command.to_string(),
        };
        self.commands.runner.start(command.to_string(), vars, job);
    }

    /// Collects finished commands and starts the bar commands that are due;
    /// called by `tick`
    pub(super) fn run_commands(&mut self) {
        for (job, outcome) in self.commands.runner.finished() {
            self.command_finished(job, outcome);
        }
        self.start_due_widgets();
    }

    /// Starts every `command` widget whose time has come and that isn't
    /// still running from last time
    fn start_due_widgets(&mut self) {
        let now = self.ticker_now();
        let due: Vec<(usize, String, u64)> = self
            .bar
            .iter()
            .enumerate()
            .filter_map(|(index, widget)| match &widget.kind {
                WidgetKind::External(External {
                    source: Source::Command { run, every },
                    ..
                }) => Some((index, run.clone(), *every)),
                _ => None,
            })
            .collect();
        if due.is_empty() {
            return;
        }

        let mut start = Vec::new();
        for (index, command, every) in due {
            let state = self.commands.widgets.entry(index).or_default();
            let every = TimeDelta::seconds(i64::try_from(every).unwrap_or(i64::MAX / 1000));
            // a clock set back doesn't hold the widget up for longer than `every`
            let next = state.next.filter(|next| *next - now <= every);
            if next.is_some_and(|next| now < next) {
                continue;
            }
            // like Python's interval timer: a run still going skips this turn
            state.next = Some(now + every);
            if !state.running {
                state.running = true;
                start.push((index, command));
            }
        }
        if start.is_empty() {
            return;
        }
        let vars = self.command_vars();
        for (index, command) in start {
            let job = Job::Widget {
                index,
                command: command.clone(),
            };
            self.commands.runner.start(command, vars.clone(), job);
        }
    }

    /// Puts a finished command's outcome where it belongs: a key's failure
    /// in a notification, a widget's output in the bar
    pub fn command_finished(&mut self, job: Job, outcome: Outcome) {
        match job {
            Job::Key { command } => {
                if let Outcome::Failure(failure) = outcome {
                    self.notify(Level::Error, failure.message(&command));
                }
            }
            Job::Widget { index, command } => self.widget_finished(index, &command, outcome),
            Job::Lua { id: None, command } => {
                if let Outcome::Failure(failure) = outcome {
                    self.notify(Level::Error, failure.message(&command));
                }
            }
            // `run_lua` calls it back
            Job::Lua {
                id: Some(id),
                command,
            } => {
                let (ok, output) = match outcome {
                    Outcome::Success(output) => (true, output),
                    Outcome::Failure(failure) => (false, failure.message(&command)),
                };
                self.lua_queue
                    .push_back(super::LuaCall::Job { id, ok, output });
            }
        }
    }

    fn widget_finished(&mut self, index: usize, command: &str, outcome: Outcome) {
        let state = self.commands.widgets.entry(index).or_default();
        state.running = false;
        // the bar may have been replaced since the command started
        let Some(WidgetKind::External(External {
            source: Source::Command { run, .. },
            text,
        })) = self.bar.get_mut(index).map(|w| &mut w.kind)
        else {
            return;
        };
        if run != command {
            return;
        }

        let error = match outcome {
            Outcome::Success(output) => {
                state.last_error = None;
                // plain text: output is never read as markup
                *text = Markup::plain(output.lines().next().unwrap_or_default());
                return;
            }
            Outcome::Failure(failure) => {
                *text = Markup::default();
                failure.message(command)
            }
        };
        if state.last_error.as_ref() != Some(&error) {
            state.last_error = Some(error.clone());
            self.notify(Level::Error, error);
        }
    }

    /// Waits for the running commands to finish (at most `max`) and puts
    /// their outcomes in place, as `tick` would; for tests
    pub fn wait_for_commands(&mut self, max: Duration) {
        for (job, outcome) in self.commands.runner.wait(max) {
            self.command_finished(job, outcome);
        }
        self.run_lua();
    }

    /// Kills every running command; called when dooit quits (dropping the
    /// app does it too)
    pub fn stop_commands(&mut self) {
        self.commands.runner.kill_all();
    }

    /// How soon to look again for finished commands, while any are running
    pub(super) fn commands_wake(&self) -> Option<Duration> {
        (self.commands.runner.in_flight() > 0).then_some(RUNNING_WAKE)
    }
}

fn workspace_id(id: Id) -> String {
    format!("Workspace_{id}")
}

/// The todo-only variables, as Python wrote them (`DOOIT_DUE` like
/// `datetime.isoformat(sep=" ")`, empty without a due date)
fn set_todo_vars(set: &mut impl FnMut(&str, String), todo: &Todo, now: NaiveDateTime) {
    set("DOOIT_STATUS", todo.status(now).name().to_string());
    set("DOOIT_URGENCY", todo.urgency.to_string());
    set("DOOIT_EFFORT", todo.effort.to_string());
    let due = todo.due.map_or_else(String::new, |due| {
        let mut text = due.format("%Y-%m-%d %H:%M:%S").to_string();
        let micros = due.nanosecond() / 1000 % 1_000_000;
        if micros != 0 {
            text.push_str(&format!(".{micros:06}"));
        }
        text
    });
    set("DOOIT_DUE", due);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bar::BarWidget;
    use crate::shell::Failure;
    use crate::store::{Store, TodoParent};

    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-12-25 10:30:00", "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn app() -> App {
        let mut store = Store::open_in_memory().unwrap();
        let home = store.add_workspace(None, "Home").unwrap();
        let todo = store
            .add_todo(TodoParent::Workspace(home), "Buy milk")
            .unwrap();
        let due = NaiveDateTime::parse_from_str("2026-12-31 17:00:00", "%Y-%m-%d %H:%M:%S");
        store
            .set_todo_field(todo, crate::store::TodoField::Due(Some(due.unwrap())))
            .unwrap();
        let mut app = App::new(store);
        app.fixed_now = Some(now());
        app
    }

    fn command_widget(run: &str, every: u64) -> BarWidget {
        BarWidget::new(WidgetKind::External(External {
            source: Source::Command {
                run: run.into(),
                every,
            },
            text: Markup::default(),
        }))
    }

    fn vars(app: &App) -> Vec<(String, String)> {
        app.command_vars()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn nothing_highlighted_sets_nothing() {
        assert!(vars(&app()).is_empty());
    }

    #[test]
    fn the_workspace_pane_gives_the_workspace() {
        let mut app = app();
        app.handle_key("j");
        let ws = app.current_workspace().unwrap();
        let id = format!("Workspace_{ws}");
        assert_eq!(
            vars(&app),
            pairs(&[
                ("DOOIT_WORKSPACE", "Home"),
                ("DOOIT_WORKSPACE_ID", &id),
                ("DOOIT_DESCRIPTION", "Home"),
                ("DOOIT_ID", &id),
            ])
        );
        // a highlighted todo in the unfocused todo pane doesn't count
        for key in ["tab", "j", "tab"] {
            app.handle_key(key);
        }
        assert!(app.current_todo().is_some());
        assert_eq!(vars(&app).len(), 4);
    }

    #[test]
    fn the_todo_pane_gives_the_todo() {
        let mut app = app();
        for key in ["j", "tab"] {
            app.handle_key(key);
        }
        // no todo highlighted yet: the workspace stands in
        assert_eq!(
            vars(&app)[3].1,
            format!("Workspace_{}", app.current_workspace().unwrap())
        );

        app.handle_key("j");
        let ws = app.current_workspace().unwrap();
        let todo = app.current_todo().unwrap();
        assert_eq!(
            vars(&app),
            pairs(&[
                ("DOOIT_WORKSPACE", "Home"),
                ("DOOIT_WORKSPACE_ID", &format!("Workspace_{ws}")),
                ("DOOIT_DESCRIPTION", "Buy milk"),
                ("DOOIT_ID", &format!("Todo_{todo}")),
                ("DOOIT_STATUS", "pending"),
                ("DOOIT_URGENCY", "1"),
                ("DOOIT_EFFORT", "0"),
                ("DOOIT_DUE", "2026-12-31 17:00:00"),
            ])
        );
    }

    #[test]
    fn due_keeps_microseconds_like_isoformat() {
        let mut vars = Vec::new();
        let mut set = |n: &str, v: String| vars.push((n.to_string(), v));
        let mut todo = app().store.todo(1).cloned().unwrap();
        todo.due = Some(now().with_nanosecond(250_000_000).unwrap());
        set_todo_vars(&mut set, &todo, now());
        assert_eq!(vars[3].1, "2026-12-25 10:30:00.250000");
    }

    #[test]
    fn widget_output_shows_its_first_line_as_plain_text() {
        let mut app = app();
        app.bar = vec![command_widget("x", 5)];
        let job = Job::Widget {
            index: 0,
            command: "x".into(),
        };
        app.command_finished(job, Outcome::Success("[red]hot[/]\nsecond".into()));
        let WidgetKind::External(external) = &app.bar[0].kind else {
            unreachable!()
        };
        assert_eq!(external.text, Markup::plain("[red]hot[/]"));
    }

    #[test]
    fn a_widget_failure_is_notified_once_per_change() {
        let mut app = app();
        app.bar = vec![command_widget("x", 5)];
        let fail = |code| Outcome::Failure(Failure::Exit { code, stderr: None });
        let job = || Job::Widget {
            index: 0,
            command: "x".into(),
        };
        let shown = |app: &mut App| app.overlay.take().is_some();

        app.command_finished(job(), fail(1));
        assert!(shown(&mut app));
        app.command_finished(job(), fail(1));
        assert!(!shown(&mut app), "the same error again");
        app.command_finished(job(), fail(2));
        assert!(shown(&mut app), "a different error");
        app.command_finished(job(), Outcome::Success("ok".into()));
        assert!(!shown(&mut app));
        app.command_finished(job(), fail(2));
        assert!(shown(&mut app), "failing again after a success");
    }

    #[test]
    fn a_result_for_a_replaced_widget_is_dropped() {
        let mut app = app();
        app.bar = vec![command_widget("new", 5)];
        let job = Job::Widget {
            index: 0,
            command: "old".into(),
        };
        app.command_finished(job, Outcome::Success("stale".into()));
        let WidgetKind::External(external) = &app.bar[0].kind else {
            unreachable!()
        };
        assert!(external.text.is_empty());
    }

    #[test]
    fn widgets_run_on_their_schedule_and_never_twice_at_once() {
        let mut app = app();
        app.bar = vec![command_widget("echo ok", 5)];
        let running = |app: &App| app.commands.widgets[&0].running;

        app.tick();
        assert!(running(&app));
        assert_eq!(app.commands.runner.in_flight(), 1);

        // due again while still running (results not collected): skipped
        app.fixed_now = Some(now() + TimeDelta::seconds(5));
        app.start_due_widgets();
        assert_eq!(app.commands.runner.in_flight(), 1);

        app.wait_for_commands(Duration::from_secs(5));
        assert!(!running(&app));
        // not due until 10s after the first run
        app.fixed_now = Some(now() + TimeDelta::seconds(9));
        app.tick();
        assert_eq!(app.commands.runner.in_flight(), 0);
        app.fixed_now = Some(now() + TimeDelta::seconds(10));
        app.tick();
        assert_eq!(app.commands.runner.in_flight(), 1);
        app.wait_for_commands(Duration::from_secs(5));
    }

    #[test]
    fn a_clock_set_back_doesnt_stall_widgets() {
        let mut app = app();
        app.bar = vec![command_widget("echo ok", 5)];
        app.tick();
        app.wait_for_commands(Duration::from_secs(5));
        app.fixed_now = Some(now() - TimeDelta::hours(1));
        app.tick();
        assert_eq!(app.commands.runner.in_flight(), 1);
        app.wait_for_commands(Duration::from_secs(5));
    }
}
