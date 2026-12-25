//! Application state and actions

mod tree_actions;

use std::collections::HashMap;

use chrono::{Local, NaiveDateTime};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::edit::{EditTarget, Editing, parse_todo_input};
use crate::format::{DEFAULT_TODO_LAYOUT, TodoColumn, edit_value};
use crate::input::Input;
use crate::keys::{KeyMap, Lookup, default_keymap};
use crate::notify::{Level, Notification};
use crate::store::{FieldChange, Id, Store, TodoField};
use crate::theme::Theme;
use crate::tree::{Expanded, Node, Row, TreeState, todo_rows, workspace_rows};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    Search,
    Sort,
    Confirm,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Search => "SEARCH",
            Mode::Sort => "SORT",
            Mode::Confirm => "CONFIRM",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Workspaces,
    Todos,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub confirm_delete: bool,
    pub expand_workspaces: bool,
    pub expand_todos: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            confirm_delete: true,
            expand_workspaces: false,
            expand_todos: false,
        }
    }
}

/// What replaces the default bar for a while
///
/// One slot, like Python's bar switcher: a new notification replaces whatever
/// is shown. Ticket 05 adds the search and sort bars.
#[derive(Clone, Debug, PartialEq)]
pub enum BarOverlay {
    Notification(Notification),
    /// "Are you sure?" before removing this item, in CONFIRM mode
    Confirm(Node),
}

pub struct App {
    pub store: Store,
    pub theme: Theme,
    pub keys: KeyMap,
    pub settings: Settings,
    /// The todo pane's columns, in order
    pub todo_layout: Vec<TodoColumn>,
    /// What the right pane shows while no workspace is highlighted
    pub dashboard: Vec<String>,
    pub mode: Mode,
    /// The edit in progress, in INSERT mode
    pub editing: Option<Editing>,
    /// What the bar shows instead of the default bar, if anything
    pub overlay: Option<BarOverlay>,
    pub focus: Focus,
    pub expanded: Expanded,
    pub workspace_tree: TreeState,
    /// One todo tree per workspace, so each keeps its own cursor
    pub todo_trees: HashMap<Id, TreeState>,
    pub should_quit: bool,
    pub username: String,
    /// Fixed time for tests; the real clock otherwise
    pub fixed_now: Option<NaiveDateTime>,
}

impl App {
    pub fn new(store: Store) -> Self {
        App {
            store,
            theme: Theme::default(),
            keys: default_keymap(),
            settings: Settings::default(),
            todo_layout: DEFAULT_TODO_LAYOUT.to_vec(),
            dashboard: DEFAULT_DASHBOARD.iter().map(|l| l.to_string()).collect(),
            mode: Mode::Normal,
            editing: None,
            overlay: None,
            focus: Focus::Workspaces,
            expanded: Expanded::default(),
            workspace_tree: TreeState::default(),
            todo_trees: HashMap::new(),
            should_quit: false,
            username: username(),
            fixed_now: None,
        }
    }

    pub fn now(&self) -> NaiveDateTime {
        self.fixed_now.unwrap_or_else(|| Local::now().naive_local())
    }

    pub fn workspace_rows(&self) -> Vec<Row> {
        workspace_rows(&self.store, &self.expanded, self.settings.expand_workspaces)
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
            Some(ws) => todo_rows(&self.store, ws, &self.expanded, self.settings.expand_todos),
            None => Vec::new(),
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

    /// Handles one key press, by its dooit name
    pub fn handle_key(&mut self, key: &str) {
        if key == "ctrl+c" {
            self.should_quit = true;
            return;
        }

        match self.mode {
            Mode::Normal => {
                if let Lookup::Run(binding) = self.keys.feed(key)
                    && let Err(message) = self.run_action(&binding.action, &binding.args)
                {
                    self.notify(Level::Error, message);
                }
            }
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
            Mode::Search | Mode::Sort => {}
        }
    }

    /// Handles pasted text: it goes into the editor, if one is open
    pub fn handle_paste(&mut self, text: &str) {
        if let Some(editing) = &mut self.editing {
            // the editor is a single line
            let text = text.replace("\r\n", " ").replace(['\n', '\r'], " ");
            editing.input.insert(&text);
        }
    }

    /// Shows a notification in the bar for a second
    pub fn notify(&mut self, level: Level, message: impl Into<Line<'static>>) {
        self.overlay = Some(BarOverlay::Notification(Notification {
            level,
            message: message.into(),
            shown_at: self.now(),
        }));
    }

    /// Runs an action by name, as bound in the key map
    pub fn run_action(&mut self, name: &str, args: &[String]) -> Result<(), String> {
        match name {
            "quit" => self.should_quit = true,
            "no_op" => {}
            "switch_focus" => self.switch_focus(),
            "move_down" => self.with_focused_tree(|t, rows| t.move_down(rows)),
            "move_up" => self.with_focused_tree(|t, rows| t.move_up(rows)),
            "go_to_top" => self.with_focused_tree(|t, rows| t.go_to_top(rows)),
            "go_to_bottom" => self.with_focused_tree(|t, rows| t.go_to_bottom(rows)),
            "edit" => match args.first() {
                Some(column) => self.start_edit(column),
                None => return Err("edit needs a column name".into()),
            },
            "edit_description" => self.start_edit("description"),
            "edit_due" => self.start_edit("due"),
            "edit_recurrence" => self.start_edit("recurrence"),
            "edit_effort" => self.start_edit("effort"),
            "add_sibling" => self.add_sibling()?,
            "add_child_node" => self.add_child()?,
            "remove_node" => self.remove_node()?,
            "shift_up" => self.shift(true)?,
            "shift_down" => self.shift(false)?,
            "toggle_expand" => self.toggle_expand()?,
            "toggle_expand_parent" => self.toggle_expand_parent()?,
            "toggle_complete" => self.toggle_complete()?,
            "increase_urgency" => self.change_urgency(1)?,
            "decrease_urgency" => self.change_urgency(-1)?,
            _ if ACTIONS.iter().any(|(n, _)| *n == name) => {}
            _ => return Err(format!("Unknown action: {name}")),
        }
        Ok(())
    }

    /// Called on every turn of the event loop, after any key press
    pub fn tick(&mut self) {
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
        let todo_column = TodoColumn::from_name(column).filter(|c| self.todo_layout.contains(c));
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
            EditTarget::Workspace(id) => self
                .store
                .set_workspace_description(id, text)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            EditTarget::Todo(id, column) => match parse_todo_input(column, text, self.now())? {
                Some(value) => self.set_todo_field(id, value).map(|_| ()),
                None => Ok(()),
            },
        }
    }

    /// Changes one field of a todo: the one save path for edits, key actions
    /// (and Lua later)
    ///
    /// Follows the store's rules (`Store::change_todo`): completion
    /// propagation, recurrence, urgency limits. Returns every field that
    /// changed, for "field changed" events.
    pub fn set_todo_field(&mut self, id: Id, value: TodoField) -> Result<Vec<FieldChange>, String> {
        let now = self.now();
        self.store
            .change_todo(id, value, now)
            .map_err(|e| e.to_string())
    }

    fn switch_focus(&mut self) {
        self.focus = match self.focus {
            // The todo pane only takes focus when it shows a workspace's todos
            Focus::Workspaces if self.current_workspace().is_some() => Focus::Todos,
            Focus::Workspaces => Focus::Workspaces,
            Focus::Todos => Focus::Workspaces,
        };
    }
}

/// The Python default `[dashboard] lines`
pub const DEFAULT_DASHBOARD: [&str; 3] = [
    "Welcome to Dooit!",
    "",
    "If you're stuck, press '?' for help.",
];

/// Every action a key can run, with the help text the help screen shows
pub const ACTIONS: &[(&str, &str)] = &[
    (
        "switch_focus",
        "Change focus between workspace and todo lists",
    ),
    ("move_down", "Move down in list"),
    ("move_up", "Move up in list"),
    ("go_to_top", "Go to top of list"),
    ("go_to_bottom", "Go to bottom of list"),
    ("edit_description", "Edit description"),
    ("edit_due", "Edit due"),
    ("edit_recurrence", "Edit recurrence"),
    ("edit_effort", "Edit effort"),
    ("edit", "Edit a column"),
    ("add_sibling", "Add sibling"),
    ("add_child_node", "Add child"),
    ("remove_node", "Remove item"),
    ("shift_up", "Shift item up"),
    ("shift_down", "Shift item down"),
    ("toggle_expand", "Toggle expand/collapse"),
    ("toggle_expand_parent", "Toggle expand/collapse of parent"),
    ("toggle_complete", "Toggle todo status"),
    ("increase_urgency", "Increase urgency"),
    ("decrease_urgency", "Decrease urgency"),
    (
        "copy_description_to_clipboard",
        "Copy description to clipboard",
    ),
    ("copy_model", "Copy item"),
    ("paste_model_below", "Paste item below"),
    ("paste_model_above", "Paste item above"),
    ("start_search", "Start search"),
    ("start_sort", "Start sort"),
    ("show_help", "Show help"),
    ("quit", "Quit dooit"),
    ("no_op", "Do nothing"),
];

/// The help text of an action
pub fn action_help(name: &str) -> Option<&'static str> {
    ACTIONS.iter().find(|(n, _)| *n == name).map(|(_, h)| *h)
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
        let [a, b] = app.store.child_workspaces(app.store.root())[..] else {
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
        for (_, action) in crate::keys::DEFAULT_KEYS {
            assert!(action_help(action).is_some(), "{action}");
        }
    }
}
