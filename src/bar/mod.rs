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

use std::collections::HashMap;
use std::num::NonZeroU64;

use chrono::{NaiveDateTime, TimeDelta};
use serde::Deserialize;
use strum::VariantNames;

use crate::app::Mode;
use crate::config::values::{Color, Strftime, TEXT, Template, style};
use crate::format::strftime;
use crate::markup::{Markup, TextStyle};
use crate::store::{Id, Store};
pub use platform::PlatformInfo;
pub use stopwatch::Stopwatch;

/// Every built-in widget type, as `type` names it
pub fn widget_types() -> impl Iterator<Item = &'static str> + Clone {
    WidgetKind::VARIANTS
        .iter()
        .copied()
        .filter(|kind| *kind != "external")
}

/// The powerline glyphs, as dooit-extras' `Powerline` named them
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, VariantNames)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Glyph {
    LowerLeftTriangle,
    LowerRightTriangle,
    UpperLeftTriangle,
    UpperRightTriangle,
    RightArrow,
    LeftArrow,
    RightRounded,
    LeftRounded,
    LeftIce,
    RightIce,
    LeftFlame,
    RightFlame,
}

impl Glyph {
    pub fn symbol(self) -> &'static str {
        use Glyph::*;
        match self {
            LowerLeftTriangle => "\u{e0b8}",
            LowerRightTriangle => "\u{e0ba}",
            UpperLeftTriangle => "\u{e0bc}",
            UpperRightTriangle => "\u{e0be}",
            RightArrow => "\u{e0b0}",
            LeftArrow => "\u{e0b2}",
            RightRounded => "\u{e0b4}",
            LeftRounded => "\u{e0b6}",
            LeftIce => "\u{e0ca} ",
            RightIce => "\u{e0c8}",
            LeftFlame => "\u{e0c2} ",
            RightFlame => "\u{e0c0} ",
        }
    }
}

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

/// A widget type and its own settings, as a `[[bar]]` entry gives them
/// (with `config::bar`'s defaults for those it leaves out)
#[derive(Clone, Debug, PartialEq, Deserialize, VariantNames)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[strum(serialize_all = "snake_case")]
pub enum WidgetKind {
    /// The mode's name, or its label
    Mode {
        #[serde(default)]
        modes: HashMap<Mode, ModeLook>,
    },
    Spacer {},
    Clock {
        time_format: Strftime,
    },
    Date {
        date_format: Strftime,
    },
    User {},
    /// The highlighted workspace, as `parent/child` when it's nested
    Workspace {
        no_workspace_text: Template<TEXT>,
    },
    Text {
        text: Template<TEXT>,
    },
    Platform {
        #[serde(skip, default = "PlatformInfo::detect")]
        info: PlatformInfo,
        icon: bool,
    },
    /// `App::ticker`, the stopwatch; the keys are bound when the bar is built
    Ticker {
        resume_key: String,
        stop_key: String,
        default_text: Template<TEXT>,
        paused_text: Template<TEXT>,
    },
    /// Completed, pending and overdue counts of the highlighted workspace's
    /// todos
    StatusIcons {
        completed_icon: Template<TEXT>,
        pending_icon: Template<TEXT>,
        overdue_icon: Template<TEXT>,
    },
    /// The percentage of the highlighted workspace's todos that are done
    WorkspaceProgress {},
    Powerline {
        glyph: Glyph,
    },
    /// A shell command; the bar is built with it as `External`
    Command {
        run: String,
        every: NonZeroU64,
    },
    #[serde(skip)]
    External(External),
}

/// A mode's own look in a `mode` widget (`modes.insert = {...}`)
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeLook {
    pub label: Option<Template<TEXT>>,
    pub color: Option<Color>,
    pub bg: Option<Color>,
    pub bold: Option<bool>,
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

/// The style a mode's look sets
fn style_of(look: &ModeLook) -> TextStyle {
    style(&look.color, &look.bg, look.bold)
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
            WidgetKind::Spacer {} => (Width::Fill, " "),
            WidgetKind::Powerline { .. } => (Width::Fit, "{}"),
            WidgetKind::WorkspaceProgress {} => (Width::Fit, " {}% "),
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
            WidgetKind::Mode { .. }
            | WidgetKind::Platform { .. }
            | WidgetKind::Ticker { .. }
            | WidgetKind::WorkspaceProgress {} => filled("primary"),
            WidgetKind::Clock { .. }
            | WidgetKind::Date { .. }
            | WidgetKind::User {}
            | WidgetKind::Workspace { .. } => filled("secondary"),
            WidgetKind::StatusIcons { .. } => filled("background3"),
            WidgetKind::Powerline { .. } => filled("background2"),
            WidgetKind::Spacer {}
            | WidgetKind::Text { .. }
            | WidgetKind::Command { .. }
            | WidgetKind::External(_) => TextStyle::default(),
        }
    }

    /// The style the whole widget is drawn in, in this mode
    pub fn full_style(&self, mode: Mode) -> TextStyle {
        let mut style = self.default_style().patch(&self.style);
        if let WidgetKind::Mode { modes } = &self.kind {
            // INSERT stands out unless the entry picks its own background
            if mode == Mode::Insert && self.style.bg.is_none() {
                style.bg = Some("secondary".into());
            }
            if let Some(look) = modes.get(&mode) {
                style = style.patch(&style_of(look));
            }
        }
        style
    }

    /// A spacer's style covers its whole width (other widgets colour only
    /// their text)
    pub fn fills(&self) -> bool {
        self.kind == WidgetKind::Spacer {}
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
            WidgetKind::Mode { modes } => {
                match modes.get(&state.mode).and_then(|l| l.label.as_ref()) {
                    Some(label) => label.0.clone(),
                    None => Markup::plain(state.mode.name()),
                }
            }
            WidgetKind::Spacer {} => Markup::plain(" "),
            WidgetKind::Clock { time_format } => Markup::plain(strftime(state.now, time_format)),
            WidgetKind::Date { date_format } => Markup::plain(strftime(state.now, date_format)),
            WidgetKind::User {} => Markup::plain(state.username),
            WidgetKind::Workspace { no_workspace_text } => match workspace_path(state) {
                Some(path) => Markup::plain(path),
                None => no_workspace_text.0.clone(),
            },
            WidgetKind::Text { text } => text.0.clone(),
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
                ..
            } => match state.ticker.state() {
                stopwatch::State::Idle => default_text.0.clone(),
                stopwatch::State::Paused => paused_text.0.clone(),
                stopwatch::State::Running => {
                    Markup::plain(stopwatch::hms(state.ticker.elapsed(state.ticker_now)))
                }
            },
            WidgetKind::StatusIcons {
                completed_icon,
                pending_icon,
                overdue_icon,
            } => match counts(state) {
                Some(counts) => {
                    let mut text = Markup::default();
                    let parts = [
                        (completed_icon, counts.completed, "green"),
                        (pending_icon, counts.pending, "yellow"),
                        (overdue_icon, counts.overdue, "red"),
                    ];
                    for (index, (icon, count, color)) in parts.into_iter().enumerate() {
                        if index > 0 {
                            text.push(" ", TextStyle::default());
                        }
                        let mut part = icon.0.clone();
                        part.push(count.to_string(), TextStyle::default());
                        text.append(part.over(&TextStyle::fg(color)));
                    }
                    text
                }
                None => Markup::default(),
            },
            WidgetKind::WorkspaceProgress {} => match counts(state) {
                Some(counts) => Markup::plain(counts.percent().to_string()),
                None => Markup::default(),
            },
            WidgetKind::Powerline { glyph } => Markup::plain(glyph.symbol()),
            WidgetKind::Command { .. } => Markup::default(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TodoParent;

    /// A widget of the kind written as TOML (`clock = { time_format = "%H" }`)
    fn widget(toml: &str) -> BarWidget {
        BarWidget::new(toml::from_str(toml).unwrap())
    }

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
        let clock = widget("clock = { time_format = '%H:%M' }");
        assert_eq!(render(&clock, &store, None, Mode::Normal), " 10:30 ");
        let user = BarWidget {
            format: Markup::parse("[red]<{}>[/]"),
            ..widget("user = {}")
        };
        assert_eq!(render(&user, &store, None, Mode::Normal), "<tester>");
    }

    #[test]
    fn no_value_means_no_text() {
        let store = Store::open_in_memory().unwrap();
        let workspace = widget("workspace = { no_workspace_text = '' }");
        assert_eq!(render(&workspace, &store, None, Mode::Normal), "");
        let progress = widget("workspace_progress = {}");
        assert_eq!(render(&progress, &store, None, Mode::Normal), "");
    }

    #[test]
    fn nested_workspaces_show_their_parent() {
        let mut store = Store::open_in_memory().unwrap();
        let work = store.add_workspace(None, "Work").unwrap();
        let reports = store.add_workspace(Some(work), "Reports").unwrap();
        let deep = store.add_workspace(Some(reports), "Q4").unwrap();
        let widget = widget("workspace = { no_workspace_text = 'none' }");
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

        let progress = widget("workspace_progress = {}");
        assert_eq!(render(&progress, &store, Some(ws), Mode::Normal), " 33% ");
        let icons = widget(
            "status_icons = { completed_icon = 'c', pending_icon = 'p', overdue_icon = 'o' }",
        );
        assert_eq!(render(&icons, &store, Some(ws), Mode::Normal), " c1 p2 o1 ");

        let empty = store.add_workspace(None, "Empty").unwrap();
        assert_eq!(render(&progress, &store, Some(empty), Mode::Normal), " 0% ");
    }

    #[test]
    fn modes_have_labels_and_insert_stands_out() {
        let store = Store::open_in_memory().unwrap();
        let plain = widget("mode = {}");
        assert_eq!(render(&plain, &store, None, Mode::Sort), " SORT ");
        assert_eq!(
            plain.full_style(Mode::Normal).bg.as_deref(),
            Some("primary")
        );
        assert_eq!(
            plain.full_style(Mode::Insert).bg.as_deref(),
            Some("secondary")
        );

        let labelled = BarWidget {
            style: TextStyle::from_settings(None, Some("red"), None),
            ..widget("mode = { modes = { insert = { label = 'INS', bg = 'green' } } }")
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
