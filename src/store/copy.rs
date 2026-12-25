//! Deep copies of items, for copy and paste
//!
//! A copy is a snapshot of the item and everything under it, taken when it's
//! copied: pasting works even after the original is changed or removed, and
//! a workspace can be pasted inside itself. Python stored only the id and
//! cloned at paste time.

use chrono::{NaiveDateTime, TimeDelta};

use super::structure::missing;
use super::{Id, Node, Result, Store, TodoField, TodoParent};

/// A todo's own values and its sub-todos, in order
#[derive(Clone, Debug, PartialEq)]
pub struct TodoCopy {
    pub description: String,
    pub due: Option<NaiveDateTime>,
    pub effort: i64,
    pub recurrence: Option<TimeDelta>,
    pub urgency: i64,
    pub pending: bool,
    pub children: Vec<TodoCopy>,
}

/// A workspace's description, its sub-workspaces and its todos, in order
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceCopy {
    pub description: String,
    pub workspaces: Vec<WorkspaceCopy>,
    pub todos: Vec<TodoCopy>,
}

impl Store {
    /// A deep copy of a todo
    pub fn copy_todo(&self, id: Id) -> Option<TodoCopy> {
        let todo = self.todo(id)?;
        Some(TodoCopy {
            description: todo.description.clone(),
            due: todo.due,
            effort: todo.effort,
            recurrence: todo.recurrence,
            urgency: todo.urgency,
            pending: todo.pending,
            children: self
                .children(Node::Todo(id))
                .into_iter()
                .filter_map(|child| self.copy_todo(child))
                .collect(),
        })
    }

    /// A deep copy of a workspace (not the root)
    pub fn copy_workspace(&self, id: Id) -> Option<WorkspaceCopy> {
        let workspace = self.workspace(id).filter(|w| !w.is_root)?;
        Some(WorkspaceCopy {
            description: workspace.description.clone(),
            workspaces: self
                .children(Node::Workspace(id))
                .into_iter()
                .filter_map(|child| self.copy_workspace(child))
                .collect(),
            todos: self
                .workspace_todos(id)
                .into_iter()
                .filter_map(|todo| self.copy_todo(todo))
                .collect(),
        })
    }

    /// Adds a copy of a todo at `position` among `parent`'s todos; returns
    /// the new top todo
    pub fn paste_todo(
        &mut self,
        copy: &TodoCopy,
        parent: TodoParent,
        position: usize,
    ) -> Result<Id> {
        self.in_transaction(|store| {
            let id = store.add_todo_copy(copy, parent)?;
            store.place(Node::Todo(id), position)?;
            Ok(id)
        })
    }

    /// Adds a copy of a workspace at `position` among `parent`'s
    /// sub-workspaces (the root when `None`); returns the new workspace
    pub fn paste_workspace(
        &mut self,
        copy: &WorkspaceCopy,
        parent: Option<Id>,
        position: usize,
    ) -> Result<Id> {
        let parent = parent.unwrap_or(self.root());
        if self.workspace(parent).is_none() {
            return Err(missing());
        }
        self.in_transaction(|store| {
            let id = store.add_workspace_copy(copy, parent)?;
            store.place(Node::Workspace(id), position)?;
            Ok(id)
        })
    }

    /// Appends a copy under `parent`, with all its children
    fn add_todo_copy(&mut self, copy: &TodoCopy, parent: TodoParent) -> Result<Id> {
        let id = self.add_todo(parent, &copy.description)?;
        let fields = [
            TodoField::Due(copy.due),
            TodoField::Effort(copy.effort),
            TodoField::Recurrence(copy.recurrence),
            TodoField::Urgency(copy.urgency),
            TodoField::Pending(copy.pending),
        ];
        for field in fields {
            // the raw write: a copy keeps its values as they were
            if field != field.read(self.todo(id).ok_or(missing())?) {
                self.set_todo_field(id, field)?;
            }
        }
        for child in &copy.children {
            self.add_todo_copy(child, TodoParent::Todo(id))?;
        }
        Ok(id)
    }

    fn add_workspace_copy(&mut self, copy: &WorkspaceCopy, parent: Id) -> Result<Id> {
        let id = self.add_workspace(Some(parent), &copy.description)?;
        for child in &copy.workspaces {
            self.add_workspace_copy(child, id)?;
        }
        for todo in &copy.todos {
            self.add_todo_copy(todo, TodoParent::Workspace(id))?;
        }
        Ok(id)
    }

    /// Runs `f` in one SQLite savepoint (a transaction that can nest); on
    /// failure rolls back and reloads, so memory matches the file again
    fn in_transaction<T>(&mut self, f: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("SAVEPOINT paste")?;
        match f(self) {
            Ok(value) => {
                self.conn.execute_batch("RELEASE paste")?;
                Ok(value)
            }
            Err(error) => {
                let _ = self.conn.execute_batch("ROLLBACK TO paste; RELEASE paste");
                let _ = self.reload();
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 3, d)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap()
    }

    /// Lines like "  name" per depth, for a todo subtree
    fn outline(store: &Store, ids: Vec<Id>, depth: usize, out: &mut Vec<String>) {
        for id in ids {
            let todo = store.todo(id).unwrap();
            out.push(format!("{}{}", "  ".repeat(depth), todo.description));
            outline(store, store.children(Node::Todo(id)), depth + 1, out);
        }
    }

    fn todo_outline(store: &Store, workspace: Id) -> Vec<String> {
        let mut out = Vec::new();
        outline(store, store.workspace_todos(workspace), 0, &mut out);
        out
    }

    #[test]
    fn a_todo_copy_keeps_every_field_and_every_level() {
        let mut store = Store::open_in_memory().unwrap();
        let w = store.add_workspace(None, "w").unwrap();
        let a = store.add_todo(TodoParent::Workspace(w), "a").unwrap();
        let b = store.add_todo(TodoParent::Todo(a), "b").unwrap();
        store.add_todo(TodoParent::Todo(b), "c").unwrap();
        store.add_todo(TodoParent::Todo(a), "d").unwrap();
        store
            .set_todo_field(b, TodoField::Due(Some(day(4))))
            .unwrap();
        store.set_todo_field(b, TodoField::Effort(3)).unwrap();
        store
            .set_todo_field(b, TodoField::Recurrence(Some(TimeDelta::days(2))))
            .unwrap();
        store.set_todo_field(b, TodoField::Urgency(4)).unwrap();
        store.set_todo_field(b, TodoField::Pending(false)).unwrap();

        let copy = store.copy_todo(a).unwrap();
        let other = store.add_workspace(None, "other").unwrap();
        let new = store
            .paste_todo(&copy, TodoParent::Workspace(other), 0)
            .unwrap();

        assert_eq!(todo_outline(&store, other), ["a", "  b", "    c", "  d"]);
        assert_eq!(store.copy_todo(new), Some(copy));
        let new_b = store.children(Node::Todo(new))[0];
        assert_ne!(new_b, b);
        let new_b = store.todo(new_b).unwrap();
        assert_eq!(
            (new_b.due, new_b.effort, new_b.urgency, new_b.pending),
            (Some(day(4)), 3, 4, false)
        );
        assert_eq!(new_b.recurrence, Some(TimeDelta::days(2)));

        // saved
        store.reload().unwrap();
        assert_eq!(todo_outline(&store, other), ["a", "  b", "    c", "  d"]);
    }

    #[test]
    fn pasting_goes_to_the_given_position_among_siblings() {
        let mut store = Store::open_in_memory().unwrap();
        let w = store.add_workspace(None, "w").unwrap();
        for name in ["x", "y", "z"] {
            store.add_todo(TodoParent::Workspace(w), name).unwrap();
        }
        let x = store.workspace_todos(w)[0];
        let copy = store.copy_todo(x).unwrap();
        store
            .paste_todo(&copy, TodoParent::Workspace(w), 2)
            .unwrap();
        assert_eq!(todo_outline(&store, w), ["x", "y", "x", "z"]);
    }

    #[test]
    fn a_workspace_copy_has_its_sub_workspaces_todos_and_sub_todos() {
        let mut store = Store::open_in_memory().unwrap();
        let w = store.add_workspace(None, "w").unwrap();
        let after = store.add_workspace(None, "after").unwrap();
        let sub = store.add_workspace(Some(w), "sub").unwrap();
        let t = store.add_todo(TodoParent::Workspace(w), "t").unwrap();
        store.add_todo(TodoParent::Todo(t), "t1").unwrap();
        let s = store.add_todo(TodoParent::Workspace(sub), "s").unwrap();
        store.add_todo(TodoParent::Todo(s), "s1").unwrap();

        let copy = store.copy_workspace(w).unwrap();
        // inside itself, below its own sub-workspace
        let new = store.paste_workspace(&copy, Some(w), 1).unwrap();
        assert_eq!(store.children(Node::Workspace(w)), [sub, new]);
        assert_eq!(store.copy_workspace(new), Some(copy.clone()));
        let new_sub = store.children(Node::Workspace(new))[0];
        assert_eq!(todo_outline(&store, new), ["t", "  t1"]);
        assert_eq!(todo_outline(&store, new_sub), ["s", "  s1"]);

        // at the top level, between w and after
        let top = store.paste_workspace(&copy, None, 1).unwrap();
        assert_eq!(
            store.children(Node::Workspace(store.root())),
            [w, top, after]
        );
    }

    #[test]
    fn the_root_cannot_be_copied() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.copy_workspace(store.root()), None);
        assert_eq!(store.copy_todo(42), None);
    }
}
