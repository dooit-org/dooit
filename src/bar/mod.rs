//! The status bar's widgets: what each `[[bar]]` entry shows
//!
//! A widget is built once from its entry (`config::bar`) and asked for its
//! text every time the bar is drawn, from the app's state at that moment
//! (`BarState`). So widgets that show data (mode, workspace, todo counts)
//! are always current without listening for changes, and those that change
//! with time alone (clock, date, ticker) only need the runtime to wake up
//! often enough (`App::next_wake`).
//!
//! The text is `Markup` with colour *names*, resolved against the theme when
//! drawn, so `set_theme` recolours the bar. Text from the config (`format`,
//! `text`, labels, icons) reads colour markup; data (descriptions, the user
//! name) never does.
//!
//! Widgets whose text comes from outside the bar (a shell command, run by
//! `app::commands`; a `dooit.widget` function, run by `app::lua`) are
//! `WidgetKind::External`: the bar shows whatever text was last stored in
//! them, so drawing never runs a command or Lua.

pub mod platform;
pub mod stopwatch;

use chrono::{NaiveDateTime, TimeDelta};

use crate::app::Mode;
use crate::format::strftime;
use crate::markup::{Markup, TextStyle};
use crate::store::{Id, Store};
pub use platform::PlatformInfo;
pub use stopwatch::Stopwatch;

/// Every built-in widget type, as `type` names it
pub const WIDGET_TYPES: &[&str] = &[
    "mode",
    "spacer",
    "clock",
    "date",
    "user",
    "workspace",
    "text",
    "platform",
    "ticker",
    "status_icons",
    "workspace_progress",
    "powerline",
    "command",
];

/// The powerline glyphs by name, as dooit-extras' `Powerline` named them
pub const POWERLINE_GLYPHS: &[(&str, &str)] = &[
    ("lower_left_triangle", "\u{e0b8}"),
    ("lower_right_triangle", "\u{e0ba}"),
    ("upper_left_triangle", "\u{e0bc}"),
    ("upper_right_triangle", "\u{e0be}"),
    ("right_arrow", "\u{e0b0}"),
    ("left_arrow", "\u{e0b2}"),
    ("right_rounded", "\u{e0b4}"),
    ("left_rounded", "\u{e0b6}"),
    ("left_ice", "\u{e0ca} "),
    ("right_ice", "\u{e0c8}"),
    ("left_flame", "\u{e0c2} "),
    ("right_flame", "\u{e0c0} "),
];

/// How wide a widget is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    /// As wide as its text; left out when there's no text
    Fit,
    Fixed(u16),
    /// Shares the space the others leave
    Fill,
}

/// One `[[bar]]` entry, ready to draw
#[derive(Clone, Debug, PartialEq)]
pub struct BarWidget {
    pub kind: WidgetKind,
    pub width: Width,
    /// The text around the value, which replaces `{}`
    pub format: Markup,
    /// The entry's `color`, `bg` and `bold`, over the type's own colours
    pub style: TextStyle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetKind {
    /// The mode's name, or its label
    Mode(Vec<(Mode, ModeLook)>),
    Spacer,
    Clock {
        time_format: String,
    },
    Date {
        date_format: String,
    },
    User,
    /// The highlighted workspace, as `parent/child` when it's nested
    Workspace {
        no_workspace_text: Markup,
    },
    Text(Markup),
    Platform {
        info: PlatformInfo,
        icon: bool,
    },
    /// `App::ticker`, the stopwatch
    Ticker {
        default_text: Markup,
        paused_text: Markup,
    },
    /// Completed, pending and overdue counts of the highlighted workspace's
    /// todos
    StatusIcons {
        completed: Markup,
        pending: Markup,
        overdue: Markup,
    },
    /// The percentage of the highlighted workspace's todos that are done
    WorkspaceProgress,
    Powerline(&'static str),
    External(External),
}

/// A mode's own look in a `mode` widget (`modes.insert = {...}`)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeLook {
    pub label: Option<Markup>,
    pub style: TextStyle,
}

/// A widget whose text something else provides; the bar shows `text`
#[derive(Clone, Debug, PartialEq)]
pub struct External {
    pub source: Source,
    pub text: Markup,
}

/// Where an external widget's text comes from
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// The first line of a shell command's output, every `every` seconds
    /// (run by `app::commands`)
    Command { run: String, every: u64 },
    /// A `dooit.widget` function (run by `app::lua`), called with the
    /// entry's own settings
    Lua {
        widget: LuaWidget,
        /// The entry's settings other than the common ones (`type`, `width`,
        /// `format`, `color`, `bg`, `bold`), as written
        options: toml::Table,
    },
}

/// A widget type `config.lua` defined with `dooit.widget(name, fn, opts)`
///
/// When its function runs: once at startup, then on each event in `on` and
/// every `every`; with neither, after every key press.
#[derive(Clone, Debug, PartialEq)]
pub struct LuaWidget {
    pub name: String,
    /// Event names (from `lua::EVENTS`)
    pub on: Vec<&'static str>,
    pub every: Option<TimeDelta>,
}

impl LuaWidget {
    /// Runs only after key presses: neither events nor an interval
    pub fn on_keys(&self) -> bool {
        self.on.is_empty() && self.every.is_none()
    }
}

/// What widgets read when drawn
pub struct BarState<'a> {
    pub mode: Mode,
    pub now: NaiveDateTime,
    pub username: &'a str,
    pub store: &'a Store,
    /// The highlighted workspace
    pub workspace: Option<Id>,
    pub ticker: &'a Stopwatch,
    /// The stopwatch's clock
    pub ticker_now: NaiveDateTime,
}

/// `text` over a background, as the Python widgets' defaults are written
fn filled(bg: &str) -> TextStyle {
    TextStyle::from_settings(Some("background1"), Some(bg), None)
}

impl BarWidget {
    /// A widget of this kind with its type's defaults
    pub fn new(kind: WidgetKind) -> Self {
        let (width, format) = match &kind {
            WidgetKind::Spacer => (Width::Fill, " "),
            WidgetKind::Powerline(_) => (Width::Fit, "{}"),
            WidgetKind::WorkspaceProgress => (Width::Fit, " {}% "),
            _ => (Width::Fit, " {} "),
        };
        BarWidget {
            kind,
            width,
            format: Markup::parse(format),
            style: TextStyle::default(),
        }
    }

    /// The type's own colours, before the entry's: Python TOML's for the
    /// widgets it had, dooit-extras' for the ones it added
    fn default_style(&self) -> TextStyle {
        match &self.kind {
            WidgetKind::Mode(_)
            | WidgetKind::Platform { .. }
            | WidgetKind::Ticker { .. }
            | WidgetKind::WorkspaceProgress => filled("primary"),
            WidgetKind::Clock { .. }
            | WidgetKind::Date { .. }
            | WidgetKind::User
            | WidgetKind::Workspace { .. } => filled("secondary"),
            WidgetKind::StatusIcons { .. } => filled("background3"),
            WidgetKind::Powerline(_) => filled("background2"),
            WidgetKind::Spacer | WidgetKind::Text(_) | WidgetKind::External(_) => {
                TextStyle::default()
            }
        }
    }

    /// The style the whole widget is drawn in, in this mode
    pub fn full_style(&self, mode: Mode) -> TextStyle {
        let mut style = self.default_style().patch(&self.style);
        if let WidgetKind::Mode(looks) = &self.kind {
            // INSERT stands out unless the entry picks its own background
            if mode == Mode::Insert && self.style.bg.is_none() {
                style.bg = Some("secondary".into());
            }
            if let Some((_, look)) = looks.iter().find(|(m, _)| *m == mode) {
                style = style.patch(&look.style);
            }
        }
        style
    }

    /// A spacer's style covers its whole width (other widgets colour only
    /// their text)
    pub fn fills(&self) -> bool {
        self.kind == WidgetKind::Spacer
    }

    /// The text to show: the value in `format`, over the widget's style;
    /// empty when there's no value
    pub fn render(&self, state: &BarState) -> Markup {
        let value = self.value(state);
        if value.is_empty() {
            return Markup::default();
        }
        self.format
            .fill(|name| name.is_empty().then(|| value.clone()))
            .over(&self.full_style(state.mode))
    }

    /// What goes in the `{}`
    fn value(&self, state: &BarState) -> Markup {
        match &self.kind {
            WidgetKind::Mode(looks) => looks
                .iter()
                .find(|(m, _)| *m == state.mode)
                .and_then(|(_, look)| look.label.clone())
                .unwrap_or_else(|| Markup::plain(state.mode.name())),
            WidgetKind::Spacer => Markup::plain(" "),
            WidgetKind::Clock { time_format } => Markup::plain(strftime(state.now, time_format)),
            WidgetKind::Date { date_format } => Markup::plain(strftime(state.now, date_format)),
            WidgetKind::User => Markup::plain(state.username),
            WidgetKind::Workspace { no_workspace_text } => match workspace_path(state) {
                Some(path) => Markup::plain(path),
                None => no_workspace_text.clone(),
            },
            WidgetKind::Text(text) => text.clone(),
            WidgetKind::Platform { info, icon } => {
                let mut text = Markup::default();
                if *icon {
                    text.push(info.icon, TextStyle::fg(info.color));
                    text.push(" ", TextStyle::default());
                }
                text.push(info.name.clone(), TextStyle::default());
                text
            }
            WidgetKind::Ticker {
                default_text,
                paused_text,
            } => match state.ticker.state() {
                stopwatch::State::Idle => default_text.clone(),
                stopwatch::State::Paused => paused_text.clone(),
                stopwatch::State::Running => {
                    Markup::plain(stopwatch::hms(state.ticker.elapsed(state.ticker_now)))
                }
            },
            WidgetKind::StatusIcons {
                completed,
                pending,
                overdue,
            } => match counts(state) {
                Some(counts) => {
                    let mut text = Markup::default();
                    let parts = [
                        (completed, counts.completed, "green"),
                        (pending, counts.pending, "yellow"),
                        (overdue, counts.overdue, "red"),
                    ];
                    for (index, (icon, count, color)) in parts.into_iter().enumerate() {
                        if index > 0 {
                            text.push(" ", TextStyle::default());
                        }
                        let mut part = icon.clone();
                        part.push(count.to_string(), TextStyle::default());
                        text.append(part.over(&TextStyle::fg(color)));
                    }
                    text
                }
                None => Markup::default(),
            },
            WidgetKind::WorkspaceProgress => match counts(state) {
                Some(counts) => Markup::plain(counts.percent().to_string()),
                None => Markup::default(),
            },
            WidgetKind::Powerline(glyph) => Markup::plain(*glyph),
            WidgetKind::External(external) => external.text.clone(),
        }
    }
}

/// The highlighted workspace's description, after its parent's when it's
/// nested (one level, like dooit-extras' `CurrentWorkspace`)
fn workspace_path(state: &BarState) -> Option<String> {
    let workspace = state.store.workspace(state.workspace?)?;
    let parent = workspace
        .parent
        .and_then(|id| state.store.workspace(id))
        .filter(|parent| !parent.is_root);
    Some(match parent {
        Some(parent) => format!("{}/{}", parent.description, workspace.description),
        None => workspace.description.clone(),
    })
}

/// How the highlighted workspace's top-level todos stand
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub completed: usize,
    /// Overdue todos count as pending too
    pub pending: usize,
    pub overdue: usize,
}

impl Counts {
    /// Whole percent done, rounded down; 0 with no todos
    pub fn percent(self) -> usize {
        let total = self.completed + self.pending;
        (100 * self.completed).checked_div(total).unwrap_or(0)
    }
}

fn counts(state: &BarState) -> Option<Counts> {
    let workspace = state.workspace?;
    state.store.workspace(workspace)?;
    let mut counts = Counts::default();
    for id in state.store.workspace_todos(workspace) {
        let Some(todo) = state.store.todo(id) else {
            continue;
        };
        if todo.pending {
            counts.pending += 1;
        } else {
            counts.completed += 1;
        }
        if todo.is_overdue(state.now) {
            counts.overdue += 1;
        }
    }
    Some(counts)
}

/// The bar dooit shows without `[[bar]]`: the mode, a gap, the clock, a
/// space and the user name, as `default.toml` writes it
pub fn default_bar() -> Vec<BarWidget> {
    let one_column = BarWidget {
        width: Width::Fixed(1),
        ..BarWidget::new(WidgetKind::Spacer)
    };
    vec![
        BarWidget::new(WidgetKind::Mode(Vec::new())),
        BarWidget::new(WidgetKind::Spacer),
        BarWidget::new(WidgetKind::Clock {
            time_format: DEFAULT_TIME_FORMAT.into(),
        }),
        one_column,
        BarWidget::new(WidgetKind::User),
    ]
}

pub const DEFAULT_TIME_FORMAT: &str = "%H:%M:%S";
pub const DEFAULT_DATE_FORMAT: &str = "%b %d";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TodoParent;

    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-12-25 10:30:00", "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn render(widget: &BarWidget, store: &Store, workspace: Option<Id>, mode: Mode) -> String {
        let ticker = Stopwatch::default();
        let state = BarState {
            mode,
            now: now(),
            username: "tester",
            store,
            workspace,
            ticker: &ticker,
            ticker_now: now(),
        };
        widget.render(&state).text()
    }

    #[test]
    fn values_go_in_the_format() {
        let store = Store::open_in_memory().unwrap();
        let clock = BarWidget::new(WidgetKind::Clock {
            time_format: "%H:%M".into(),
        });
        assert_eq!(render(&clock, &store, None, Mode::Normal), " 10:30 ");
        let user = BarWidget {
            format: Markup::parse("[red]<{}>[/]"),
            ..BarWidget::new(WidgetKind::User)
        };
        assert_eq!(render(&user, &store, None, Mode::Normal), "<tester>");
    }

    #[test]
    fn no_value_means_no_text() {
        let store = Store::open_in_memory().unwrap();
        let workspace = BarWidget::new(WidgetKind::Workspace {
            no_workspace_text: Markup::default(),
        });
        assert_eq!(render(&workspace, &store, None, Mode::Normal), "");
        let progress = BarWidget::new(WidgetKind::WorkspaceProgress);
        assert_eq!(render(&progress, &store, None, Mode::Normal), "");
    }

    #[test]
    fn nested_workspaces_show_their_parent() {
        let mut store = Store::open_in_memory().unwrap();
        let work = store.add_workspace(None, "Work").unwrap();
        let reports = store.add_workspace(Some(work), "Reports").unwrap();
        let deep = store.add_workspace(Some(reports), "Q4").unwrap();
        let widget = BarWidget::new(WidgetKind::Workspace {
            no_workspace_text: Markup::plain("none"),
        });
        assert_eq!(render(&widget, &store, Some(work), Mode::Normal), " Work ");
        assert_eq!(
            render(&widget, &store, Some(reports), Mode::Normal),
            " Work/Reports "
        );
        assert_eq!(
            render(&widget, &store, Some(deep), Mode::Normal),
            " Reports/Q4 "
        );
        assert_eq!(render(&widget, &store, None, Mode::Normal), " none ");
    }

    #[test]
    fn counts_cover_top_level_todos() {
        let mut store = Store::open_in_memory().unwrap();
        let ws = store.add_workspace(None, "Work").unwrap();
        let parent = TodoParent::Workspace(ws);
        let done = store.add_todo(parent, "done").unwrap();
        let mut todo = store.todo(done).unwrap().clone();
        todo.pending = false;
        store.save_todo(todo).unwrap();
        let late = store.add_todo(parent, "late").unwrap();
        let mut todo = store.todo(late).unwrap().clone();
        todo.due = Some(now() - chrono::TimeDelta::days(1));
        store.save_todo(todo).unwrap();
        store.add_todo(parent, "open").unwrap();
        store.add_todo(TodoParent::Todo(late), "child").unwrap();

        let progress = BarWidget::new(WidgetKind::WorkspaceProgress);
        assert_eq!(render(&progress, &store, Some(ws), Mode::Normal), " 33% ");
        let icons = BarWidget::new(WidgetKind::StatusIcons {
            completed: Markup::plain("c"),
            pending: Markup::plain("p"),
            overdue: Markup::plain("o"),
        });
        assert_eq!(render(&icons, &store, Some(ws), Mode::Normal), " c1 p2 o1 ");

        let empty = store.add_workspace(None, "Empty").unwrap();
        assert_eq!(render(&progress, &store, Some(empty), Mode::Normal), " 0% ");
    }

    #[test]
    fn modes_have_labels_and_insert_stands_out() {
        let store = Store::open_in_memory().unwrap();
        let plain = BarWidget::new(WidgetKind::Mode(Vec::new()));
        assert_eq!(render(&plain, &store, None, Mode::Sort), " SORT ");
        assert_eq!(
            plain.full_style(Mode::Normal).bg.as_deref(),
            Some("primary")
        );
        assert_eq!(
            plain.full_style(Mode::Insert).bg.as_deref(),
            Some("secondary")
        );

        let look = ModeLook {
            label: Some(Markup::plain("INS")),
            style: TextStyle::from_settings(None, Some("green"), None),
        };
        let labelled = BarWidget {
            style: TextStyle::from_settings(None, Some("red"), None),
            ..BarWidget::new(WidgetKind::Mode(vec![(Mode::Insert, look)]))
        };
        assert_eq!(render(&labelled, &store, None, Mode::Insert), " INS ");
        assert_eq!(
            labelled.full_style(Mode::Insert).bg.as_deref(),
            Some("green")
        );
        // the entry's own bg wins over INSERT's secondary
        assert_eq!(labelled.full_style(Mode::Normal).bg.as_deref(), Some("red"));
    }
}
