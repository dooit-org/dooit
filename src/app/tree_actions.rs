//! The structural actions on both trees: adding, removing, shifting and
//! expanding items, and a todo's status and urgency
//!
//! Each action works on the focused tree's highlighted item and, like Python,
//! reports "No item selected" when there isn't one. The data changes are
//! `Store` methods; this file decides which item and moves the cursors.

use super::{App, BarOverlay, Focus, Mode};
use crate::notify::Level;
use crate::store::{Id, Removed, TodoField, TodoParent};
use crate::tree::{Node, Row, TreeState, todo_rows};

/// Python's `NoNodeError` message
pub const NO_ITEM: &str = "No item selected";

fn db(error: rusqlite::Error) -> String {
    error.to_string()
}

impl App {
    /// The focused tree's highlighted item
    pub fn focused_node(&self) -> Option<Node> {
        match self.focus {
            Focus::Workspaces => self.current_workspace().map(Node::Workspace),
            Focus::Todos => self.current_todo().map(Node::Todo),
        }
    }

    fn require_node(&self) -> Result<Node, String> {
        self.focused_node().ok_or_else(|| NO_ITEM.to_string())
    }

    /// Puts the cursor of the tree that shows `node` on it
    pub fn highlight(&mut self, node: Node) {
        match node {
            Node::Workspace(_) => self.workspace_tree.cursor = Some(node),
            Node::Todo(id) => {
                if let Some(ws) = self.store.todo_workspace(id) {
                    self.todo_trees.entry(ws).or_default().cursor = Some(node);
                }
            }
        }
    }

    /// `a`: a new item below the highlighted one (or the first item of an
    /// empty tree), going straight into editing its description
    ///
    /// An item left with an empty description stays, like Python.
    pub(super) fn add_sibling(&mut self) -> Result<(), String> {
        if self.editing.is_some() {
            return Ok(());
        }
        let node = match self.focus {
            Focus::Workspaces => {
                let id = if self.workspace_rows().is_empty() {
                    self.store.add_workspace(None, "")
                } else {
                    let current = self.current_workspace().ok_or(NO_ITEM)?;
                    self.store.insert_workspace_after(current, "")
                };
                Node::Workspace(id.map_err(db)?)
            }
            Focus::Todos => {
                let Some(ws) = self.current_workspace() else {
                    return Ok(());
                };
                let id = if self.todo_rows().is_empty() {
                    self.store.add_todo(TodoParent::Workspace(ws), "")
                } else {
                    let current = self.current_todo().ok_or(NO_ITEM)?;
                    self.store.insert_todo_after(current, "")
                };
                let id = id.map_err(db)?;
                self.store.reopen_ancestors(id).map_err(db)?;
                Node::Todo(id)
            }
        };
        self.highlight(node);
        self.start_edit("description");
        Ok(())
    }

    /// `A`: a new last child of the highlighted item, which expands
    pub(super) fn add_child(&mut self) -> Result<(), String> {
        let parent = self.require_node()?;
        let child = match parent {
            Node::Workspace(id) => {
                Node::Workspace(self.store.add_workspace(Some(id), "").map_err(db)?)
            }
            Node::Todo(id) => {
                let child = self.store.add_todo(TodoParent::Todo(id), "").map_err(db)?;
                self.store.reopen_ancestors(child).map_err(db)?;
                Node::Todo(child)
            }
        };
        self.expanded.set(parent, true);
        self.highlight(child);
        self.start_edit("description");
        Ok(())
    }

    /// `xx`: removes the highlighted item, after asking unless
    /// `confirm_delete` is off
    pub(super) fn remove_node(&mut self) -> Result<(), String> {
        let node = self.require_node()?;
        if self.settings.confirm_delete {
            self.overlay = Some(BarOverlay::Confirm(node));
            self.mode = Mode::Confirm;
            Ok(())
        } else {
            self.remove(node).map(|_| ())
        }
    }

    /// Any key answers the confirm bar; only `y` (either case) removes
    pub(super) fn answer_confirm(&mut self, key: &str) {
        self.mode = Mode::Normal;
        let Some(BarOverlay::Confirm(node)) = self.overlay.take() else {
            return;
        };
        if key.to_lowercase() == "y" {
            match self.remove(node) {
                Ok(_) => self.notify(Level::Error, "The items were deleted"),
                Err(message) => self.notify(Level::Error, message),
            }
        } else {
            self.notify(Level::Info, "The items were retained");
        }
    }

    /// Removes an item with everything under it, and their expand state
    ///
    /// A cursor left on a removed row stays at the same row number (the next
    /// item, or the last), like Python. With no workspace left highlighted,
    /// the right pane goes back to the dashboard.
    pub fn remove(&mut self, node: Node) -> Result<Removed, String> {
        let todo_workspace = match node {
            Node::Todo(id) => self.store.todo_workspace(id),
            Node::Workspace(_) => None,
        };
        let rows_before = self.tree_rows(todo_workspace);
        let cursor_index = self.tree_state(todo_workspace).index(&rows_before);

        let removed = match node {
            Node::Workspace(id) => self.store.remove_workspace(id),
            Node::Todo(id) => self.store.remove_todo(id),
        }
        .map_err(db)?;

        for workspace in &removed.workspaces {
            self.expanded.forget(Node::Workspace(workspace.id));
            self.todo_trees.remove(&workspace.id);
        }
        for todo in &removed.todos {
            self.expanded.forget(Node::Todo(todo.id));
        }

        let rows = self.tree_rows(todo_workspace);
        let state = self.tree_state(todo_workspace);
        if let Some(index) = cursor_index
            && state.index(&rows).is_none()
        {
            state.cursor = rows
                .get(index.min(rows.len().saturating_sub(1)))
                .map(|r| r.node);
        }

        if self.focus == Focus::Todos && self.current_workspace().is_none() {
            self.focus = Focus::Workspaces;
        }
        Ok(removed)
    }

    /// Rows of the workspace tree (`None`) or of a workspace's todo tree
    fn tree_rows(&self, todo_workspace: Option<Id>) -> Vec<Row> {
        match todo_workspace {
            None => self.workspace_rows(),
            Some(ws) => todo_rows(&self.store, ws, &self.expanded, self.settings.expand_todos),
        }
    }

    fn tree_state(&mut self, todo_workspace: Option<Id>) -> &mut TreeState {
        match todo_workspace {
            None => &mut self.workspace_tree,
            Some(ws) => self.todo_trees.entry(ws).or_default(),
        }
    }

    /// `K`/`J`: swaps the highlighted item with its sibling above/below
    pub(super) fn shift(&mut self, up: bool) -> Result<(), String> {
        match self.require_node()? {
            Node::Workspace(id) => self.store.shift_workspace(id, up),
            Node::Todo(id) => self.store.shift_todo(id, up),
        }
        .map(|_| ())
        .map_err(db)
    }

    /// `z`: expands or collapses the highlighted item
    pub(super) fn toggle_expand(&mut self) -> Result<(), String> {
        let node = self.require_node()?;
        self.expanded.toggle(node);
        Ok(())
    }

    /// `Z`: jumps to the highlighted item's parent and expands or collapses it
    pub(super) fn toggle_expand_parent(&mut self) -> Result<(), String> {
        let parent = match self.require_node()? {
            Node::Workspace(id) => self
                .store
                .workspace(id)
                .and_then(|w| w.parent)
                .filter(|&p| p != self.store.root())
                .map(Node::Workspace),
            Node::Todo(id) => self
                .store
                .todo(id)
                .and_then(|t| t.parent_todo)
                .map(Node::Todo),
        };
        if let Some(parent) = parent {
            self.highlight(parent);
            self.expanded.toggle(parent);
        }
        Ok(())
    }

    /// `c`: completes or reopens the highlighted todo (decision B)
    pub(super) fn toggle_complete(&mut self) -> Result<(), String> {
        if self.focus != Focus::Todos {
            return Ok(());
        }
        let id = self.current_todo().ok_or(NO_ITEM)?;
        let pending = self.store.todo(id).is_some_and(|t| t.pending);
        self.set_todo_field(id, TodoField::Pending(!pending))
            .map(|_| ())
    }

    /// `=`/`-`: raises or lowers the highlighted todo's urgency, within 1–4
    pub(super) fn change_urgency(&mut self, delta: i64) -> Result<(), String> {
        if self.focus != Focus::Todos {
            return Ok(());
        }
        let id = self.current_todo().ok_or(NO_ITEM)?;
        let urgency = self.store.todo(id).map_or(1, |t| t.urgency);
        self.set_todo_field(id, TodoField::Urgency(urgency + delta))
            .map(|_| ())
    }
}
