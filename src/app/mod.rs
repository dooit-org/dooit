//! Application state and actions

mod actions;
mod commands;
mod copy_paste;
mod help;
mod lua;
mod reload;
mod search_sort;
mod tree_actions;

pub use actions::{Action, action_help};
pub use commands::{Job, RUN_ACTION};
pub use help::{HelpGroup, HelpRow, HelpScreen};
pub use lua::{LuaCall, MAX_ROUNDS};
pub use search_sort::SortBar;

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use chrono::{Local, NaiveDateTime, Utc};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use serde::Deserialize;
use strum::{IntoStaticStr, VariantNames};

use crate::appearance::Appearance;
use crate::bar::{BarState, BarWidget, Stopwatch, WidgetKind};
use crate::dashboard::Dashboard;
use crate::edit::{EditTarget, Editing, parse_todo_input};
use crate::format::{Formats, TodoColumn, edit_value};
use crate::input::Input;
use crate::keys::{KeyMap, Lookup};
use crate::lua::Event;
use crate::notify::{Level, Notice, Notification};
use crate::schedule::WidgetRun;
use crate::search;
use crate::shell::Runner;
use crate::store::{
    FieldChange, Id, Removed, Store, TodoCopy, TodoField, TodoParent, WorkspaceCopy,
};
use crate::theme::Theme;
use crate::tree::{Expanded, Node, Row, TreeState};

/// The mode: `NORMAL` as the bar shows it, `normal` in `[[bar]] modes`
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, IntoStaticStr, VariantNames,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "UPPERCASE")]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Search,
    Sort,
    Confirm,
}

impl Mode {
    pub fn name(self) -> &'static str {
        self.into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Workspaces,
    Todos,
}

/// `[general]`
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub confirm_delete: bool,
    pub expand_workspaces: bool,
    pub expand_todos: bool,
}

/// What replaces the default bar for a while
///
/// One slot, like Python's bar switcher: a new notification replaces whatever
/// is shown (and dismisses a search, sort or confirm bar without acting).
#[derive(Clone, Debug, PartialEq)]
pub enum BarOverlay {
    Notification(Notification),
    /// "Are you sure?" before removing this item, in CONFIRM mode
    Confirm(Node),
    /// The search query being typed, in SEARCH mode
    Search {
        input: Input,
        /// The tree it filters: the workspace tree (`None`) or a
        /// workspace's todo tree
        tree: Option<Id>,
    },
    /// The sort options, in SORT mode
    Sort(SortBar),
}

pub struct App {
    pub store: Store,
    /// The theme on screen; everything drawn takes its colours from here
    pub theme: Theme,
    /// Every theme `set_theme` can switch to: the built-ins, then the user's
    pub themes: Vec<Theme>,
    pub keys: KeyMap,
    pub settings: Settings,
    /// The todo pane's columns, in order
    pub todo_layout: Vec<TodoColumn>,
    /// How each column looks (`[todo.*]`, `[workspace.description]`)
    pub formats: Formats,
    /// What the right pane shows while no workspace is highlighted
    pub dashboard: Dashboard,
    /// Borders and the unfocused pane's fading (`[appearance]`)
    pub appearance: Appearance,
    /// The workspace pane is hidden (`toggle_workspaces`): the right pane
    /// takes the full width
    pub workspaces_hidden: bool,
    /// The bar's widgets, left to right (`[[bar]]`)
    pub bar: Vec<BarWidget>,
    /// The ticker widgets' stopwatch, one for the whole app
    pub ticker: Stopwatch,
    /// Shell commands running in the background (`run` keys, `command`
    /// widgets); dropping the app kills them
    pub runner: Runner<Job>,
    pub mode: Mode,
    /// The edit in progress, in INSERT mode
    pub editing: Option<Editing>,
    /// What the bar shows instead of the default bar, if anything
    pub overlay: Option<BarOverlay>,
    /// The help screen, while it's open; it takes every key
    pub help: Option<HelpScreen>,
    /// A message box over everything (config problems at startup); the next
    /// key dismisses it
    pub notice: Option<Notice>,
    pub focus: Focus,
    pub expanded: Expanded,
    pub workspace_tree: TreeState,
    /// One todo tree per workspace, so each keeps its own cursor
    pub todo_trees: HashMap<Id, TreeState>,
    /// The last todo copied with `Y`, shared by every todo tree (decision D)
    pub todo_clipboard: Option<TodoCopy>,
    /// The last workspace copied with `Y`
    pub workspace_clipboard: Option<WorkspaceCopy>,
    /// Text for the system clipboard, waiting for the runtime to send it
    /// (OSC 52); see `take_clipboard_text`
    pub clipboard_text: Option<String>,
    /// `config.lua`'s Lua state, if there is one
    pub lua: Option<mlua::Lua>,
    /// Lua calls waiting for `run_lua`
    pub lua_queue: VecDeque<LuaCall>,
    /// The selection and mode Lua last saw, to notice changes
    lua_seen: lua::Seen,
    /// When each Lua or `command` bar widget runs next, and its last
    /// error, by its index in `bar`
    widget_runs: HashMap<usize, WidgetRun>,
    pub should_quit: bool,
    pub username: String,
    /// Fixed time for tests; the real clock otherwise
    pub fixed_now: Option<NaiveDateTime>,
}

impl App {
    /// An app with the default settings (`default.toml`)
    pub fn new(store: Store) -> Self {
        let defaults = crate::config::defaults();
        let mut app = App {
            store,
            theme: Theme::default(),
            themes: Theme::builtins(),
            keys: KeyMap::new(),
            settings: defaults.general.clone(),
            todo_layout: defaults.todo_layout(),
            formats: defaults.formats(),
            dashboard: defaults.dashboard.clone(),
            appearance: defaults.appearance,
            workspaces_hidden: false,
            bar: Vec::new(),
            ticker: Stopwatch::default(),
            runner: Runner::default(),
            mode: Mode::Normal,
            editing: None,
            overlay: None,
            help: None,
            notice: None,
            focus: Focus::Workspaces,
            expanded: Expanded::default(),
            workspace_tree: TreeState::default(),
            todo_trees: HashMap::new(),
            todo_clipboard: None,
            workspace_clipboard: None,
            clipboard_text: None,
            lua: None,
            lua_queue: VecDeque::new(),
            lua_seen: lua::Seen::default(),
            widget_runs: HashMap::new(),
            should_quit: false,
            username: username(),
            fixed_now: None,
        };
        crate::config::apply::apply_bindings(&mut app, defaults, &mut Default::default());
        app
    }

    pub fn now(&self) -> NaiveDateTime {
        self.fixed_now.unwrap_or_else(|| Local::now().naive_local())
    }

    /// The stopwatch's clock: UTC, so a change of local time (daylight
    /// saving) doesn't jump it; `fixed_now` in tests
    pub(crate) fn ticker_now(&self) -> NaiveDateTime {
        self.fixed_now.unwrap_or_else(|| Utc::now().naive_utc())
    }

    /// What the bar's widgets read when drawn
    pub fn bar_state(&self) -> BarState<'_> {
        BarState {
            mode: self.mode,
            now: self.now(),
            username: &self.username,
            store: &self.store,
            workspace: self.current_workspace(),
            ticker: &self.ticker,
            ticker_now: self.ticker_now(),
        }
    }

    /// How soon something on screen changes by itself, when that's sooner
    /// than the runtime's own wake-ups: a running ticker's next second, or a
    /// shell command finishing, or a Lua timer
    pub fn next_wake(&self) -> Option<Duration> {
        let ticking = self
            .bar
            .iter()
            .any(|w| matches!(w.kind, WidgetKind::Ticker { .. }));
        let ticker = if ticking {
            self.ticker.next_change(self.ticker_now())
        } else {
            None
        };
        [ticker, self.commands_wake(), self.lua_wake()]
            .into_iter()
            .flatten()
            .min()
    }

    pub fn workspace_rows(&self) -> Vec<Row> {
        self.tree_rows(None)
    }

    /// The highlighted workspace, whose todos the right pane shows
    pub fn current_workspace(&self) -> Option<Id> {
        match self.workspace_tree.cursor {
            Some(Node::Workspace(id)) if self.store.workspace(id).is_some() => Some(id),
            _ => None,
        }
    }

    pub fn todo_rows(&self) -> Vec<Row> {
        match self.current_workspace() {
            Some(ws) => self.tree_rows(Some(ws)),
            None => Vec::new(),
        }
    }

    /// Rows of the workspace tree (`None`) or of a workspace's todo tree
    ///
    /// While the tree has a search filter every node shows expanded and rows
    /// that don't match are dimmed (decision E).
    pub fn tree_rows(&self, todo_workspace: Option<Id>) -> Vec<Row> {
        let (top, filter, expand) = match todo_workspace {
            None => (
                (self
                    .store
                    .children(Node::Workspace(self.store.root()))
                    .into_iter())
                .map(Node::Workspace)
                .collect(),
                self.workspace_tree.filter.as_str(),
                self.settings.expand_workspaces,
            ),
            Some(ws) => (
                (self.store.workspace_todos(ws).into_iter())
                    .map(Node::Todo)
                    .collect(),
                self.todo_trees.get(&ws).map_or("", |t| t.filter.as_str()),
                self.settings.expand_todos,
            ),
        };
        let expand = expand || !filter.is_empty();
        let mut rows = crate::tree::rows(&self.store, top, &self.expanded, expand);
        if !filter.is_empty() {
            for row in &mut rows {
                row.dimmed = !search::matches(filter, self.store.description(row.node));
            }
        }
        rows
    }

    /// The state of the workspace tree (`None`) or of a workspace's todo tree
    pub fn tree_state(&mut self, todo_workspace: Option<Id>) -> &mut TreeState {
        match todo_workspace {
            None => &mut self.workspace_tree,
            Some(ws) => self.todo_trees.entry(ws).or_default(),
        }
    }

    /// Which tree has focus: the workspace tree (`None`) or the highlighted
    /// workspace's todo tree
    fn focused_tree(&self) -> Option<Option<Id>> {
        match self.focus {
            Focus::Workspaces => Some(None),
            Focus::Todos => self.current_workspace().map(Some),
        }
    }

    pub fn todo_tree(&self) -> Option<&TreeState> {
        self.current_workspace()
            .and_then(|ws| self.todo_trees.get(&ws))
    }

    /// The highlighted todo, if the todo pane has one
    pub fn current_todo(&self) -> Option<Id> {
        match self.todo_tree()?.cursor {
            Some(Node::Todo(id)) if self.store.todo(id).is_some() => Some(id),
            _ => None,
        }
    }

    /// Runs `f` on the focused tree with its current rows
    fn with_focused_tree(&mut self, f: impl FnOnce(&mut TreeState, &[Row])) {
        match self.focus {
            Focus::Workspaces => {
                let rows = self.workspace_rows();
                f(&mut self.workspace_tree, &rows);
            }
            Focus::Todos => {
                let Some(ws) = self.current_workspace() else {
                    return;
                };
                let rows = self.todo_rows();
                f(self.todo_trees.entry(ws).or_default(), &rows);
            }
        }
    }

    /// Handles one key press, by its dooit name, then runs the Lua it set
    /// off (and the Lua widgets that catch up after every key)
    pub fn handle_key(&mut self, key: &str) {
        self.key(key);
        self.queue_key_widgets();
        self.run_lua();
    }

    fn key(&mut self, key: &str) {
        if key == "ctrl+c" {
            self.should_quit = true;
            return;
        }
        // the key that dismisses the notice does nothing else; `y` can make
        // its message stop showing
        if let Some(notice) = self.notice.take() {
            if let (Some(marker), "y") = (notice.never_again, key) {
                let _ = marker.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(marker, "");
            }
            return;
        }
        if self.help.is_some() {
            self.help_key(key);
            return;
        }

        match self.mode {
            Mode::Normal => match self.keys.feed(key) {
                Lookup::Run(binding) => {
                    if let Err(message) = self.run_action(&binding.action, &binding.args) {
                        self.notify(Level::Error, message);
                    }
                }
                // an unbound escape clears the focused tree's search, like Python
                Lookup::NoMatch if key == "escape" => self.clear_search(),
                _ => {}
            },
            Mode::Insert => match key {
                // there's no cancel: both save (decision A)
                "escape" | "enter" => self.stop_edit(),
                _ => {
                    if let Some(editing) = &mut self.editing {
                        editing.input.keypress(key);
                    }
                }
            },
            Mode::Confirm => self.answer_confirm(key),
            Mode::Search => self.search_key(key),
            Mode::Sort => self.sort_key(key),
        }
    }

    /// Handles pasted text: it goes into the editor or the search bar, if
    /// one is open
    pub fn handle_paste(&mut self, text: &str) {
        self.paste(text);
        self.run_lua();
    }

    fn paste(&mut self, text: &str) {
        if self.help.is_some() || self.notice.is_some() {
            return;
        }
        // both are a single line
        let text = text.replace("\r\n", " ").replace(['\n', '\r'], " ");
        if let Some(editing) = &mut self.editing {
            editing.input.insert(&text);
        } else if let Some(BarOverlay::Search { input, .. }) = &mut self.overlay {
            input.insert(&text);
            self.apply_search();
        }
    }

    /// Shows a notification in the bar for a second
    pub fn notify(&mut self, level: Level, message: impl Into<Line<'static>>) {
        // a bar waiting for keys is dismissed, as Python's bar switcher did
        if matches!(self.mode, Mode::Search | Mode::Sort | Mode::Confirm) {
            self.mode = Mode::Normal;
        }
        self.overlay = Some(BarOverlay::Notification(Notification {
            level,
            message: message.into(),
            shown_at: self.now(),
        }));
    }

    /// Runs an action by name, as bound in the key map
    pub fn run_action(&mut self, name: &str, args: &[String]) -> Result<(), String> {
        let Ok(action) = name.parse::<Action>() else {
            match args.first() {
                Some(command) if name == RUN_ACTION => self.run_key_command(command),
                None if name == RUN_ACTION => return Err("run needs a command".into()),
                // run by `run_lua` once the key is handled
                _ if self.is_lua_action(name) => self.lua_queue.push_back(LuaCall::Action {
                    name: name.to_string(),
                    args: args.to_vec(),
                }),
                _ => return Err(format!("Unknown action: {name}")),
            }
            return Ok(());
        };
        let arg = args.first().map(String::as_str);
        match action {
            Action::Quit => self.should_quit = true,
            Action::NoOp => {}
            Action::SwitchFocus => self.switch_focus(),
            Action::ToggleWorkspaces => self.toggle_workspaces(),
            Action::MoveDown => self.with_focused_tree(|t, rows| t.move_down(rows)),
            Action::MoveUp => self.with_focused_tree(|t, rows| t.move_up(rows)),
            Action::GoToTop => self.with_focused_tree(|t, rows| t.go_to_top(rows)),
            Action::GoToBottom => self.with_focused_tree(|t, rows| t.go_to_bottom(rows)),
            Action::Edit => self.start_edit(arg.ok_or("edit needs a column name")?),
            Action::EditDescription => self.start_edit("description"),
            Action::EditDue => self.start_edit("due"),
            Action::EditRecurrence => self.start_edit("recurrence"),
            Action::EditEffort => self.start_edit("effort"),
            Action::AddSibling => self.add_sibling()?,
            Action::AddChildNode => self.add_child()?,
            Action::RemoveNode => self.remove_node()?,
            Action::ShiftUp => self.shift(true)?,
            Action::ShiftDown => self.shift(false)?,
            Action::ToggleExpand => self.toggle_expand()?,
            Action::ToggleExpandParent => self.toggle_expand_parent()?,
            Action::ToggleComplete => self.toggle_complete()?,
            Action::IncreaseUrgency => self.change_urgency(1)?,
            Action::DecreaseUrgency => self.change_urgency(-1)?,
            Action::CopyDescriptionToClipboard => self.copy_description()?,
            Action::CopyModel => self.copy_model()?,
            Action::PasteModelBelow => self.paste_model(true)?,
            Action::PasteModelAbove => self.paste_model(false)?,
            Action::StartSearch => self.start_search()?,
            Action::StartSort => self.start_sort()?,
            Action::ShowHelp => self.show_help(),
            Action::TickerResume => {
                let now = self.ticker_now();
                self.ticker.resume(now);
            }
            Action::TickerStop => {
                let now = self.ticker_now();
                self.ticker.stop(now);
            }
            Action::SetTheme => {
                if let Err(message) = self.set_theme(arg.unwrap_or_default()) {
                    self.notify(Level::Warning, message);
                }
            }
            Action::Notify => {
                let level = args.get(1).map(|l| l.parse::<Level>());
                let level = level.transpose().map_err(|_| {
                    let levels = Level::VARIANTS.join(", ");
                    format!("notify's level is one of {levels}")
                })?;
                self.notify(
                    level.unwrap_or(Level::Info),
                    arg.unwrap_or_default().to_string(),
                );
            }
        }
        Ok(())
    }

    /// Switches to the theme called `name`; the next draw recolours
    /// everything. An unknown name keeps the current theme and says which
    /// one was meant.
    pub fn set_theme(&mut self, name: &str) -> Result<(), String> {
        match self.themes.iter().find(|t| t.name == name) {
            Some(theme) => {
                self.theme = theme.clone();
                Ok(())
            }
            None => {
                let names = self.themes.iter().map(|t| t.name.as_str());
                let mut message = format!("No such theme: {name}");
                if let Some(close) = crate::config::closest(name, names) {
                    message.push_str(&format!(", did you mean {close}?"));
                }
                Err(message)
            }
        }
    }

    /// Called on every turn of the event loop, after any key press: expires
    /// notifications, collects finished shell commands, starts the bar's
    /// commands that are due and runs Lua timers and callbacks
    pub fn tick(&mut self) {
        // first: a command's failure brings up a notification of its own
        self.run_commands();
        self.run_lua();
        if let Some(BarOverlay::Notification(n)) = &self.overlay
            && n.is_expired(self.now())
        {
            self.overlay = None;
        }
    }

    /// Starts editing a column of the focused tree's highlighted item
    ///
    /// Like Python, a column missing from the layout is reported even when
    /// nothing is highlighted.
    pub fn start_edit(&mut self, column: &str) {
        let todo_column = column
            .parse::<TodoColumn>()
            .ok()
            .filter(|c| self.todo_layout.contains(c));
        let in_layout = match self.focus {
            // workspaces only show their description
            Focus::Workspaces => column == "description",
            Focus::Todos => todo_column.is_some(),
        };
        if !in_layout {
            let bold = Style::new().add_modifier(Modifier::BOLD);
            let message = Line::from(vec![
                Span::raw("No such column: "),
                Span::styled(column.to_string(), bold),
            ]);
            self.notify(Level::Error, message);
            return;
        }

        let target = match self.focus {
            Focus::Workspaces => self.current_workspace().map(EditTarget::Workspace),
            Focus::Todos => todo_column
                .zip(self.current_todo())
                .map(|(column, id)| EditTarget::Todo(id, column)),
        };
        let Some(target) = target else {
            return;
        };

        let text = match target {
            EditTarget::Workspace(id) => self.store.workspace(id).map(|w| w.description.clone()),
            EditTarget::Todo(id, column) => self
                .store
                .todo(id)
                .map(|t| edit_value(t, column, self.now())),
        };
        self.editing = Some(Editing {
            target,
            input: Input::new(&text.unwrap_or_default()),
        });
        self.mode = Mode::Insert;
    }

    /// Ends the edit in progress, saving what was typed
    pub fn stop_edit(&mut self) {
        self.mode = Mode::Normal;
        let Some(editing) = self.editing.take() else {
            return;
        };
        let text = editing.input.value().trim().to_string();
        if let Err(message) = self.save_edit(editing.target, &text) {
            self.notify(Level::Error, message);
        }
    }

    fn save_edit(&mut self, target: EditTarget, text: &str) -> Result<(), String> {
        match target {
            EditTarget::Workspace(id) => self.set_workspace_description(id, text),
            EditTarget::Todo(id, column) => match parse_todo_input(column, text, self.now())? {
                Some(value) => self.set_todo_field(id, value).map(|_| ()),
                None => Ok(()),
            },
        }
    }

    /// Changes one field of a todo: the one save path for edits, key actions
    /// and Lua
    ///
    /// Follows the store's rules (`Store::change_todo`): completion
    /// propagation, recurrence, urgency limits. Fires a "field changed"
    /// event for every field that changed (on this todo or others) and
    /// returns them.
    pub fn set_todo_field(&mut self, id: Id, value: TodoField) -> Result<Vec<FieldChange>, String> {
        let now = self.now();
        let changes = self
            .store
            .change_todo(id, value, now)
            .map_err(|e| e.to_string())?;
        self.fire_changes(&changes);
        Ok(changes)
    }

    /// Adds an empty todo, last under `parent`
    ///
    /// The add paths here are the only ones, for keys and Lua alike. A new
    /// todo is pending, so it reopens completed ancestors (decision B). The
    /// description comes after, through `set_todo_field` /
    /// `set_workspace_description`, as when it's typed in, so the same
    /// events fire.
    pub fn add_todo(&mut self, parent: TodoParent) -> Result<Id, String> {
        let id = self.store.add_todo(parent, "").map_err(|e| e.to_string())?;
        self.reopen_ancestors(id)?;
        Ok(id)
    }

    /// Adds an empty item right below `sibling` (see `add_todo`)
    pub fn insert_after(&mut self, sibling: Node) -> Result<Node, String> {
        let node = (self.store.insert_after(sibling, "")).map_err(|e| e.to_string())?;
        if let Node::Todo(id) = node {
            self.reopen_ancestors(id)?;
        }
        Ok(node)
    }

    /// Adds an empty workspace, last under `parent` (top level for `None`;
    /// see `add_todo`)
    pub fn add_workspace(&mut self, parent: Option<Id>) -> Result<Id, String> {
        self.store
            .add_workspace(parent, "")
            .map_err(|e| e.to_string())
    }

    /// After adding a todo: its pending state reopens completed ancestors
    /// (decision B), firing their status events
    pub fn reopen_ancestors(&mut self, id: Id) -> Result<(), String> {
        let changes = self.store.reopen_ancestors(id).map_err(|e| e.to_string())?;
        self.fire_changes(&changes);
        Ok(())
    }

    /// Changes a workspace's description: the one save path for the editor
    /// and Lua; fires `workspace_description_changed` when it changed
    pub fn set_workspace_description(&mut self, id: Id, text: &str) -> Result<(), String> {
        let old = self
            .store
            .set_workspace_description(id, text)
            .map_err(|e| e.to_string())?;
        if old != text {
            self.fire(Event::workspace_description_changed(
                id,
                old,
                text.to_string(),
            ));
        }
        Ok(())
    }

    /// Fires the removed events for everything a removal took, parents first
    pub(super) fn fire_removed(&mut self, removed: &Removed) {
        if self.lua.is_none() {
            return;
        }
        for workspace in &removed.workspaces {
            self.fire(Event::workspace_removed(workspace));
        }
        let now = self.now();
        for todo in &removed.todos {
            self.fire(Event::todo_removed(todo, now));
        }
    }

    fn switch_focus(&mut self) {
        self.focus = match self.focus {
            // The todo pane only takes focus when it shows a workspace's todos
            Focus::Workspaces if self.current_workspace().is_some() => Focus::Todos,
            Focus::Workspaces => Focus::Workspaces,
            // the workspace pane is out of sight: `toggle_workspaces` brings
            // it back
            Focus::Todos if self.workspaces_hidden => Focus::Todos,
            Focus::Todos => Focus::Workspaces,
        };
    }

    /// Hides the workspace pane, the todos taking the full width and focus,
    /// or shows it again and focuses it
    ///
    /// With no workspace highlighted the pane still hides (the dashboard
    /// takes the full width) and focus stays on the hidden workspace tree,
    /// so moving down highlights a workspace whose todos then show.
    fn toggle_workspaces(&mut self) {
        self.workspaces_hidden = !self.workspaces_hidden;
        self.focus = if self.workspaces_hidden && self.current_workspace().is_some() {
            Focus::Todos
        } else {
            Focus::Workspaces
        };
    }
}

fn username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "user".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with(names: &[&str]) -> App {
        let mut store = Store::open_in_memory().unwrap();
        for name in names {
            store.add_workspace(None, name).unwrap();
        }
        App::new(store)
    }

    fn press(app: &mut App, keys: &[&str]) {
        for key in keys {
            app.handle_key(key);
        }
    }

    #[test]
    fn j_and_k_move_the_workspace_cursor() {
        let mut app = app_with(&["a", "b", "c"]);
        press(&mut app, &["j", "j"]);
        let rows = app.workspace_rows();
        assert_eq!(app.workspace_tree.index(&rows), Some(1));
        press(&mut app, &["k"]);
        assert_eq!(app.workspace_tree.index(&rows), Some(0));
    }

    #[test]
    fn gg_and_g_jump_to_the_ends() {
        let mut app = app_with(&["a", "b", "c"]);
        press(&mut app, &["G"]);
        let rows = app.workspace_rows();
        assert_eq!(app.workspace_tree.index(&rows), Some(2));
        press(&mut app, &["g", "g"]);
        assert_eq!(app.workspace_tree.index(&rows), Some(0));
    }

    #[test]
    fn tab_only_focuses_todos_when_a_workspace_is_highlighted() {
        let mut app = app_with(&["a"]);
        press(&mut app, &["tab"]);
        assert_eq!(app.focus, Focus::Workspaces);
        press(&mut app, &["j", "tab"]);
        assert_eq!(app.focus, Focus::Todos);
        press(&mut app, &["tab"]);
        assert_eq!(app.focus, Focus::Workspaces);
    }

    #[test]
    fn each_workspace_keeps_its_own_todo_cursor() {
        use crate::store::TodoParent;

        let mut app = app_with(&["a", "b"]);
        let [a, b] = app.store.children(Node::Workspace(app.store.root()))[..] else {
            unreachable!()
        };
        for ws in [a, b] {
            for name in ["1", "2", "3"] {
                app.store.add_todo(TodoParent::Workspace(ws), name).unwrap();
            }
        }
        let cursor = |app: &App| {
            app.current_todo()
                .map(|id| app.store.todo(id).unwrap().description.clone())
        };

        // third todo of a
        press(&mut app, &["j", "tab", "j", "j", "j", "tab"]);
        assert_eq!(cursor(&app).as_deref(), Some("3"));

        // first todo of b
        press(&mut app, &["j"]);
        assert_eq!(app.current_workspace(), Some(b));
        assert_eq!(cursor(&app), None);
        press(&mut app, &["tab", "j", "tab"]);
        assert_eq!(cursor(&app).as_deref(), Some("1"));

        // back to a, still on its third todo
        press(&mut app, &["k"]);
        assert_eq!(cursor(&app).as_deref(), Some("3"));
    }

    #[test]
    fn quitting() {
        let mut app = app_with(&[]);
        press(&mut app, &["ctrl+q"]);
        assert!(app.should_quit);

        let mut app = app_with(&[]);
        press(&mut app, &["ctrl+c"]);
        assert!(app.should_quit);
    }

    #[test]
    fn unknown_actions_are_errors() {
        let mut app = app_with(&[]);
        assert!(app.run_action("fly", &[]).is_err());
        assert!(app.run_action("no_op", &[]).is_ok());
    }

    #[test]
    fn every_default_key_runs_a_known_action() {
        for binding in crate::config::defaults().keys.values() {
            let crate::config::KeyBinding::Action(binding) = binding else {
                panic!("{binding:?}")
            };
            assert!(action_help(&binding.action).is_some(), "{binding:?}");
        }
    }
}
