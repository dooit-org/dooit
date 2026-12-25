//! Telling an item apart from a later one that reuses its id
//!
//! The tables have no `AUTOINCREMENT` (they must stay as Python dooit made
//! them), so SQLite gives the next row `max(id) + 1`: remove the newest todo,
//! add another, and the new one has the old one's id. Lua handles hold an id
//! and must never reach the new item through it (DECISIONS.md: a handle to a
//! removed item reads `nil`).
//!
//! So the store keeps, for the session, when each id was last given up, on a
//! clock of its own. An item's *life* is that time (0 if its id was never
//! given up): a handle remembers the life it was made in and only reaches the
//! item while the life is the same.
//!
//! An id is given up when dooit removes the item, and when a reload finds the
//! item gone *or different*: another program may have removed it and added
//! another under the same id, which can't be told from an edit, so an item
//! another program changed counts as a new one. Items it left alone keep
//! their lives.

use std::collections::HashMap;

use super::{Id, Store, Todo, Workspace};

/// An item's life: see the module docs
pub type Life = u64;

#[derive(Debug, Default)]
pub(super) struct Lives {
    clock: u64,
    todos: HashMap<Id, Life>,
    workspaces: HashMap<Id, Life>,
}

impl Lives {
    /// A tick of the clock, for ids given up together
    fn tick(&mut self) -> Life {
        self.clock += 1;
        self.clock
    }

    pub(super) fn removed(&mut self, todos: &[Todo], workspaces: &[Workspace]) {
        if todos.is_empty() && workspaces.is_empty() {
            return;
        }
        let now = self.tick();
        self.todos.extend(todos.iter().map(|t| (t.id, now)));
        self.workspaces
            .extend(workspaces.iter().map(|w| (w.id, now)));
    }

    /// After a reload: every item that's gone or no longer the same
    pub(super) fn reloaded(
        &mut self,
        old_todos: &HashMap<Id, Todo>,
        new_todos: &HashMap<Id, Todo>,
        old_workspaces: &HashMap<Id, Workspace>,
        new_workspaces: &HashMap<Id, Workspace>,
    ) {
        let todos: Vec<Todo> = changed(old_todos, new_todos);
        let workspaces: Vec<Workspace> = changed(old_workspaces, new_workspaces);
        self.removed(&todos, &workspaces);
    }
}

fn changed<T: Clone + PartialEq>(old: &HashMap<Id, T>, new: &HashMap<Id, T>) -> Vec<T> {
    old.iter()
        .filter(|(id, item)| new.get(id) != Some(item))
        .map(|(_, item)| item.clone())
        .collect()
}

impl Store {
    /// The store's clock now: a handle made from something that happened at
    /// this time (an event) checks the item's life hasn't changed since
    pub fn clock(&self) -> Life {
        self.lives.clock
    }

    /// The life of the todo with this id, if there is one
    pub fn todo_life(&self, id: Id) -> Option<Life> {
        self.todo(id)
            .map(|_| self.lives.todos.get(&id).copied().unwrap_or(0))
    }

    /// The life of the workspace with this id, if there is one (never the
    /// hidden root)
    pub fn workspace_life(&self, id: Id) -> Option<Life> {
        self.workspace(id)
            .filter(|w| !w.is_root)
            .map(|_| self.lives.workspaces.get(&id).copied().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use crate::store::{Node, Store, TodoParent};

    #[test]
    fn an_id_reused_after_a_removal_starts_a_new_life() {
        let mut store = Store::open_in_memory().unwrap();
        let ws = store.add_workspace(None, "Work").unwrap();
        let a = store.add_todo(TodoParent::Workspace(ws), "a").unwrap();
        let b = store.add_todo(TodoParent::Workspace(ws), "b").unwrap();
        let (life_a, life_b) = (store.todo_life(a), store.todo_life(b));

        store.remove(Node::Todo(b)).unwrap();
        assert_eq!(store.todo_life(b), None);
        let c = store.add_todo(TodoParent::Workspace(ws), "c").unwrap();
        assert_eq!(c, b, "SQLite reuses the newest id");
        assert!(store.todo_life(c).is_some());
        assert_ne!(store.todo_life(c), life_b);
        assert_eq!(store.todo_life(a), life_a);
    }

    #[test]
    fn a_reload_gives_up_only_items_that_are_gone_or_different() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dooit.db");
        let mut store = Store::open(&path).unwrap();
        let ws = store.add_workspace(None, "Work").unwrap();
        let other_ws = store.add_workspace(None, "Home").unwrap();
        let a = store.add_todo(TodoParent::Workspace(ws), "a").unwrap();
        let b = store.add_todo(TodoParent::Workspace(ws), "b").unwrap();
        let before = |s: &Store| (s.todo_life(a), s.todo_life(b), s.workspace_life(ws));
        let lives = before(&store);

        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute("UPDATE todo SET description = 'b!' WHERE id = ?1", [b])
            .unwrap();
        other
            .execute("DELETE FROM workspace WHERE id = ?1", [other_ws])
            .unwrap();
        store.reload().unwrap();

        let after = before(&store);
        assert_eq!((after.0, after.2), (lives.0, lives.2));
        assert_ne!(after.1, lives.1);
        assert_eq!(store.workspace_life(other_ws), None);
        assert_eq!(store.workspace_life(store.root()), None);
    }
}
