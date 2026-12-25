//! Picking up changes another program made to the database (decision G)
//!
//! The runtime asks every second; the store answers from SQLite's
//! `data_version`, which only changes when another connection commits, so
//! dooit's own writes never trigger a reload, and from the file at the path,
//! to catch it being replaced (`Store::changed_elsewhere`; the store then
//! opens the new file). A reload rebuilds every tree
//! from the store and keeps what the user was doing: cursors stay on their
//! items (or, for removed items, on the same row, as Python's refresh did),
//! expand state and search filters stay, and an edit in progress keeps its
//! text unless its item is gone.

use super::{App, BarOverlay, Focus, Mode};
use crate::edit::EditTarget;
use crate::notify::Level;
use crate::store::{Id, Store};
use crate::tree::Node;

impl App {
    /// Reloads if another program changed the database; returns whether it
    /// did. Called by the runtime once a second.
    pub fn reload_if_changed(&mut self) -> bool {
        match self.store.changed_elsewhere() {
            Ok(true) => {
                self.reload();
                true
            }
            // a busy or unreadable file is tried again next time
            _ => false,
        }
    }

    /// Reads everything from the database again, keeping cursors, expand
    /// state, filters and the edit in progress where their items still exist
    pub fn reload(&mut self) {
        let trees: Vec<Option<Id>> = std::iter::once(None)
            .chain(self.todo_trees.keys().copied().map(Some))
            .collect();
        let rows_before: Vec<(Option<Id>, Option<usize>)> = trees
            .iter()
            .map(|&tree| {
                let rows = self.tree_rows(tree);
                (tree, self.tree_state(tree).index(&rows))
            })
            .collect();

        if let Err(error) = self.store.reload() {
            self.notify(
                Level::Error,
                format!("Couldn't reload the database: {error}"),
            );
            return;
        }

        let store = &self.store;
        self.todo_trees
            .retain(|&ws, _| store.workspace(ws).is_some());
        self.expanded.retain(|node| exists(store, node));

        for (tree, index) in rows_before {
            if tree.is_some_and(|ws| !self.todo_trees.contains_key(&ws)) {
                continue;
            }
            let rows = self.tree_rows(tree);
            let state = self.tree_state(tree);
            if state.index(&rows).is_none() {
                state.cursor = index
                    .and_then(|i| rows.get(i.min(rows.len().saturating_sub(1))))
                    .map(|r| r.node);
            }
            if !state.filter.is_empty() {
                state.leave_dimmed(&rows);
            }
        }

        if self.focus == Focus::Todos && self.current_workspace().is_none() {
            self.focus = Focus::Workspaces;
        }
        self.drop_stale_bars();
    }

    fn exists(&self, node: Node) -> bool {
        exists(&self.store, node)
    }

    /// Ends an edit, confirm, sort or search whose item went away
    fn drop_stale_bars(&mut self) {
        let editing_gone = self.editing.as_ref().is_some_and(|e| {
            !self.exists(match e.target {
                EditTarget::Workspace(id) => Node::Workspace(id),
                EditTarget::Todo(id, _) => Node::Todo(id),
            })
        });
        if editing_gone {
            self.editing = None;
            self.mode = Mode::Normal;
            self.notify(
                Level::Warning,
                "The item being edited was removed by another program",
            );
        }

        let bar_gone = match &self.overlay {
            Some(BarOverlay::Confirm(node)) => !self.exists(*node),
            Some(BarOverlay::Sort(bar)) => !self.exists(bar.node),
            Some(BarOverlay::Search { tree: Some(ws), .. }) => self.store.workspace(*ws).is_none(),
            _ => false,
        };
        if bar_gone {
            self.overlay = None;
            self.mode = Mode::Normal;
        }
    }
}

/// Whether an item is still in the store
fn exists(store: &Store, node: Node) -> bool {
    match node {
        Node::Workspace(id) => store.workspace(id).is_some(),
        Node::Todo(id) => store.todo(id).is_some(),
    }
}
