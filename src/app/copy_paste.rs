//! Copying and pasting: `y` puts the description on the system clipboard,
//! `Y` copies the whole item, `p`/`P` paste a deep copy below/above
//!
//! A paste goes where the cursor is, as a sibling of the highlighted item, in
//! any workspace (decision D). Todos share one clipboard across every todo
//! tree; workspaces have their own.

use super::tree_actions::NO_ITEM;
use super::{App, Focus};
use crate::notify::Level;
use crate::store::TodoParent;
use crate::tree::Node;

/// Python's message for pasting before copying anything
pub const NOTHING_COPIED: &str = "No model in clipboard";

impl App {
    /// `y`: queues the highlighted item's description for the system clipboard
    pub(super) fn copy_description(&mut self) -> Result<(), String> {
        let node = self.focused_node().ok_or(NO_ITEM)?;
        self.clipboard_text = Some(self.store.description(node).to_string());
        self.notify(Level::Info, "Copied to clipboard".to_string());
        Ok(())
    }

    /// The text waiting for the system clipboard, if any; the runtime sends
    /// it to the terminal
    pub fn take_clipboard_text(&mut self) -> Option<String> {
        self.clipboard_text.take()
    }

    /// `Y`: copies the highlighted item with everything under it
    pub(super) fn copy_model(&mut self) -> Result<(), String> {
        let node = self.focused_node().ok_or(NO_ITEM)?;
        let kind = match node {
            Node::Workspace(id) => {
                self.workspace_clipboard = self.store.copy_workspace(id);
                "Workspace"
            }
            Node::Todo(id) => {
                self.todo_clipboard = self.store.copy_todo(id);
                "Todo"
            }
        };
        self.notify(Level::Info, format!("{kind} was copied to clipboard"));
        Ok(())
    }

    /// `p`/`P`: pastes the focused tree's copied item below or above the
    /// highlighted one (at the end of the tree when nothing is highlighted),
    /// and highlights it
    pub(super) fn paste_model(&mut self, below: bool) -> Result<(), String> {
        let db = |e: rusqlite::Error| e.to_string();
        let offset = usize::from(below);
        let node = match self.focus {
            Focus::Workspaces => {
                let copy = self.workspace_clipboard.clone().ok_or(NOTHING_COPIED)?;
                let (parent, position) = match self.current_workspace() {
                    Some(id) => (
                        self.store.workspace(id).and_then(|w| w.parent),
                        self.store.position(Node::Workspace(id)).map_err(db)? + offset,
                    ),
                    None => (None, usize::MAX),
                };
                Node::Workspace(
                    self.store
                        .paste_workspace(&copy, parent, position)
                        .map_err(db)?,
                )
            }
            Focus::Todos => {
                let Some(workspace) = self.current_workspace() else {
                    return Ok(());
                };
                let copy = self.todo_clipboard.clone().ok_or(NOTHING_COPIED)?;
                let (parent, position) = match self.current_todo() {
                    Some(id) => (
                        self.store.todo_parent(id).ok_or(NO_ITEM)?,
                        self.store.position(Node::Todo(id)).map_err(db)? + offset,
                    ),
                    None => (TodoParent::Workspace(workspace), usize::MAX),
                };
                let id = self.store.paste_todo(&copy, parent, position).map_err(db)?;
                if copy.todo.pending {
                    // a pending todo under a completed one reopens it (decision B)
                    self.reopen_ancestors(id)?;
                }
                Node::Todo(id)
            }
        };
        self.highlight(node);
        Ok(())
    }
}
