//! Changing the shape of the trees: inserting, moving and removing items
//!
//! Ordering only ever touches the siblings of the item that moved (decision
//! C); Python renumbered every row of the table on insert.

use rusqlite::params;

use super::{Id, Result, Store, Todo, Workspace};

/// Everything a removal took away, children included, for "removed" events
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Removed {
    pub workspaces: Vec<Workspace>,
    pub todos: Vec<Todo>,
}

impl Store {
    /// Adds a workspace right below `sibling`, under the same parent
    pub fn insert_workspace_after(&mut self, sibling: Id, description: &str) -> Result<Id> {
        let parent = self.workspace_parent(sibling)?;
        let position = self.workspace_position(sibling)? + 1;
        let id = self.add_workspace(Some(parent), description)?;
        self.place_workspace(id, position)?;
        Ok(id)
    }

    /// Adds a todo right below `sibling`, under the same parent
    pub fn insert_todo_after(&mut self, sibling: Id, description: &str) -> Result<Id> {
        let parent = self.todo_parent(sibling).ok_or(missing())?;
        let position = self.todo_position(sibling)? + 1;
        let id = self.add_todo(parent, description)?;
        self.place_todo(id, position)?;
        Ok(id)
    }

    /// Moves a workspace to `position` among its siblings (clamped), saving
    /// the new order of those siblings only
    pub fn place_workspace(&mut self, id: Id, position: usize) -> Result<()> {
        let parent = self.workspace_parent(id)?;
        let mut order = self.child_workspaces(parent);
        order.retain(|&w| w != id);
        order.insert(position.min(order.len()), id);
        self.renumber_workspaces(&order)
    }

    /// Moves a todo to `position` among its siblings (clamped), saving the new
    /// order of those siblings only
    pub fn place_todo(&mut self, id: Id, position: usize) -> Result<()> {
        let parent = self.todo_parent(id).ok_or(missing())?;
        let mut order = self.todo_children(parent);
        order.retain(|&t| t != id);
        order.insert(position.min(order.len()), id);
        self.renumber_todos(&order)
    }

    /// Swaps a workspace with its sibling above (`up`) or below; false at the end
    pub fn shift_workspace(&mut self, id: Id, up: bool) -> Result<bool> {
        let parent = self.workspace_parent(id)?;
        let count = self.child_workspaces(parent).len();
        let position = self.workspace_position(id)?;
        let Some(target) = shifted(position, count, up) else {
            return Ok(false);
        };
        self.place_workspace(id, target)?;
        Ok(true)
    }

    /// Swaps a todo with its sibling above (`up`) or below; false at the end
    pub fn shift_todo(&mut self, id: Id, up: bool) -> Result<bool> {
        let parent = self.todo_parent(id).ok_or(missing())?;
        let count = self.todo_children(parent).len();
        let position = self.todo_position(id)?;
        let Some(target) = shifted(position, count, up) else {
            return Ok(false);
        };
        self.place_todo(id, target)?;
        Ok(true)
    }

    /// Deletes a todo and every todo under it
    pub fn remove_todo(&mut self, id: Id) -> Result<Removed> {
        if self.todo(id).is_none() {
            return Err(missing());
        }
        let mut removed = Removed::default();
        self.collect_todo(id, &mut removed.todos);
        self.delete(&removed)?;
        Ok(removed)
    }

    /// Deletes a workspace with its sub-workspaces and all of their todos,
    /// like the ORM's cascades
    pub fn remove_workspace(&mut self, id: Id) -> Result<Removed> {
        match self.workspace(id) {
            Some(w) if !w.is_root => {}
            _ => return Err(missing()),
        }
        let mut removed = Removed::default();
        self.collect_workspace(id, &mut removed);
        self.delete(&removed)?;
        Ok(removed)
    }

    fn collect_todo(&self, id: Id, todos: &mut Vec<Todo>) {
        todos.extend(self.todo(id).cloned());
        for child in self.child_todos(id) {
            self.collect_todo(child, todos);
        }
    }

    fn collect_workspace(&self, id: Id, removed: &mut Removed) {
        removed.workspaces.extend(self.workspace(id).cloned());
        for todo in self.workspace_todos(id) {
            self.collect_todo(todo, &mut removed.todos);
        }
        for child in self.child_workspaces(id) {
            self.collect_workspace(child, removed);
        }
    }

    /// Deletes the rows in one transaction, then forgets them
    fn delete(&mut self, removed: &Removed) -> Result<()> {
        let tx = self.conn.savepoint()?;
        // children before parents, in case foreign keys are enforced
        for todo in removed.todos.iter().rev() {
            tx.execute("DELETE FROM todo WHERE id = ?1", params![todo.id])?;
        }
        for workspace in removed.workspaces.iter().rev() {
            tx.execute("DELETE FROM workspace WHERE id = ?1", params![workspace.id])?;
        }
        tx.commit()?;
        self.lives.removed(&removed.todos, &removed.workspaces);

        for todo in &removed.todos {
            self.todos.remove(&todo.id);
        }
        for workspace in &removed.workspaces {
            self.workspaces.remove(&workspace.id);
        }
        Ok(())
    }

    /// Saves `order_index = position` for every listed workspace whose index changes
    pub(super) fn renumber_workspaces(&mut self, order: &[Id]) -> Result<()> {
        let tx = self.conn.savepoint()?;
        for (index, &id) in order.iter().enumerate() {
            let index = index as i64;
            if let Some(w) = self.workspaces.get_mut(&id)
                && w.order_index != index
            {
                tx.execute(
                    "UPDATE workspace SET order_index = ?1 WHERE id = ?2",
                    params![index, id],
                )?;
                w.order_index = index;
            }
        }
        tx.commit()
    }

    /// Saves `order_index = position` for every listed todo whose index changes
    pub(super) fn renumber_todos(&mut self, order: &[Id]) -> Result<()> {
        let tx = self.conn.savepoint()?;
        for (index, &id) in order.iter().enumerate() {
            let index = index as i64;
            if let Some(t) = self.todos.get_mut(&id)
                && t.order_index != index
            {
                tx.execute(
                    "UPDATE todo SET order_index = ?1 WHERE id = ?2",
                    params![index, id],
                )?;
                t.order_index = index;
            }
        }
        tx.commit()
    }

    pub(super) fn workspace_parent(&self, id: Id) -> Result<Id> {
        self.workspace(id)
            .filter(|w| !w.is_root)
            .and_then(|w| w.parent)
            .ok_or(missing())
    }

    /// Where a workspace is among its siblings, from 0
    pub fn workspace_position(&self, id: Id) -> Result<usize> {
        let parent = self.workspace_parent(id)?;
        self.child_workspaces(parent)
            .iter()
            .position(|&w| w == id)
            .ok_or(missing())
    }

    /// Where a todo is among its siblings, from 0
    pub fn todo_position(&self, id: Id) -> Result<usize> {
        let parent = self.todo_parent(id).ok_or(missing())?;
        self.todo_children(parent)
            .iter()
            .position(|&t| t == id)
            .ok_or(missing())
    }
}

/// The position one step up or down, if there is one
fn shifted(position: usize, count: usize, up: bool) -> Option<usize> {
    if up {
        position.checked_sub(1)
    } else {
        Some(position + 1).filter(|&p| p < count)
    }
}

pub(super) fn missing() -> rusqlite::Error {
    rusqlite::Error::QueryReturnedNoRows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TodoParent;

    fn orders(store: &Store, ids: &[Id]) -> Vec<i64> {
        ids.iter()
            .map(|&id| store.todo(id).unwrap().order_index)
            .collect()
    }

    fn names(store: &Store, ids: Vec<Id>) -> Vec<String> {
        ids.into_iter()
            .map(|id| store.todo(id).unwrap().description.clone())
            .collect()
    }

    /// Workspace "w" with todos a, b, c; b has children b1, b2
    fn sample() -> (Store, Id, [Id; 5]) {
        let mut store = Store::open_in_memory().unwrap();
        let w = store.add_workspace(None, "w").unwrap();
        let a = store.add_todo(TodoParent::Workspace(w), "a").unwrap();
        let b = store.add_todo(TodoParent::Workspace(w), "b").unwrap();
        let c = store.add_todo(TodoParent::Workspace(w), "c").unwrap();
        let b1 = store.add_todo(TodoParent::Todo(b), "b1").unwrap();
        let b2 = store.add_todo(TodoParent::Todo(b), "b2").unwrap();
        (store, w, [a, b, c, b1, b2])
    }

    fn db_order(store: &Store, id: Id) -> i64 {
        store
            .conn()
            .query_row("SELECT order_index FROM todo WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap()
    }

    #[test]
    fn inserting_a_sibling_puts_it_right_below() {
        let (mut store, w, [a, ..]) = sample();
        let new = store.insert_todo_after(a, "new").unwrap();
        assert_eq!(
            names(&store, store.workspace_todos(w)),
            ["a", "new", "b", "c"]
        );
        assert_eq!(db_order(&store, new), 1);
    }

    #[test]
    fn inserting_renumbers_only_the_siblings() {
        let (mut store, w, [a, b, c, b1, b2]) = sample();
        let other = store.add_workspace(None, "other").unwrap();
        let o1 = store.add_todo(TodoParent::Workspace(other), "o1").unwrap();
        let o2 = store.add_todo(TodoParent::Workspace(other), "o2").unwrap();
        let before = orders(&store, &[b1, b2, o1, o2]);

        store.insert_todo_after(a, "new").unwrap();
        assert_eq!(orders(&store, &[b1, b2, o1, o2]), before);
        assert_eq!(orders(&store, &[a, b, c]), [0, 2, 3]);
        assert_eq!(db_order(&store, c), 3);
        assert_eq!(db_order(&store, o2), 1);

        // and inserting a child only renumbers the other children
        store.insert_todo_after(b1, "b1.5").unwrap();
        assert_eq!(orders(&store, &[a, b, c, o1, o2]), [0, 2, 3, 0, 1]);
        assert_eq!(names(&store, store.child_todos(b)), ["b1", "b1.5", "b2"]);
        let _ = w;
    }

    #[test]
    fn workspaces_insert_among_their_siblings_only() {
        let mut store = Store::open_in_memory().unwrap();
        let a = store.add_workspace(None, "a").unwrap();
        let b = store.add_workspace(None, "b").unwrap();
        let a1 = store.add_workspace(Some(a), "a1").unwrap();
        let new = store.insert_workspace_after(a, "new").unwrap();
        assert_eq!(store.child_workspaces(store.root()), [a, new, b]);
        assert_eq!(store.workspace(a1).unwrap().order_index, 0);
        assert_eq!(store.workspace(new).unwrap().parent, Some(store.root()));
    }

    #[test]
    fn appending_after_a_gap_still_goes_last() {
        let (mut store, w, [a, b, c, ..]) = sample();
        store.remove_todo(b).unwrap();
        let d = store.add_todo(TodoParent::Workspace(w), "d").unwrap();
        assert_eq!(store.workspace_todos(w), [a, c, d]);
    }

    #[test]
    fn shifting_swaps_with_the_neighbour_and_stops_at_the_ends() {
        let (mut store, w, [a, b, c, ..]) = sample();
        assert!(store.shift_todo(c, true).unwrap());
        assert_eq!(store.workspace_todos(w), [a, c, b]);
        assert!(store.shift_todo(a, false).unwrap());
        assert_eq!(store.workspace_todos(w), [c, a, b]);
        assert!(!store.shift_todo(c, true).unwrap());
        assert!(!store.shift_todo(b, false).unwrap());
        assert_eq!(db_order(&store, b), 2);
    }

    #[test]
    fn shifting_works_across_gaps_in_the_order() {
        let mut store = Store::open_in_memory().unwrap();
        let w = store.add_workspace(None, "w").unwrap();
        let a = store.add_workspace(None, "a").unwrap();
        let x = store.add_todo(TodoParent::Workspace(w), "x").unwrap();
        let y = store.add_todo(TodoParent::Workspace(w), "y").unwrap();
        let mut todo = store.todo(y).unwrap().clone();
        todo.order_index = 7;
        store.save_todo(todo).unwrap();

        // Python's +-1 would give 1 and 6 and change nothing
        store.shift_todo(y, true).unwrap();
        assert_eq!(store.workspace_todos(w), [y, x]);

        assert!(store.shift_workspace(a, true).unwrap());
        assert_eq!(store.child_workspaces(store.root()), [a, w]);
    }

    #[test]
    fn removing_a_todo_removes_its_subtree() {
        let (mut store, w, [a, b, c, b1, b2]) = sample();
        let deep = store.add_todo(TodoParent::Todo(b1), "deep").unwrap();
        let removed = store.remove_todo(b).unwrap();
        let ids: Vec<Id> = removed.todos.iter().map(|t| t.id).collect();
        assert_eq!(ids, [b, b1, deep, b2]);
        assert_eq!(store.workspace_todos(w), [a, c]);
        for id in [b, b1, b2, deep] {
            assert!(store.todo(id).is_none());
        }
        let left: i64 = store
            .conn()
            .query_row("SELECT COUNT(*) FROM todo", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 2);
    }

    #[test]
    fn removing_a_workspace_cascades_like_the_orm() {
        let (mut store, w, _) = sample();
        let sub = store.add_workspace(Some(w), "sub").unwrap();
        let sub_todo = store.add_todo(TodoParent::Workspace(sub), "s").unwrap();
        store.add_todo(TodoParent::Todo(sub_todo), "s1").unwrap();
        let keep = store.add_workspace(None, "keep").unwrap();
        let kept = store.add_todo(TodoParent::Workspace(keep), "k").unwrap();

        let removed = store.remove_workspace(w).unwrap();
        assert_eq!(removed.workspaces.len(), 2);
        assert_eq!(removed.todos.len(), 7);
        assert_eq!(store.workspaces().map(|w| w.id).collect::<Vec<_>>(), [keep]);
        assert_eq!(store.todos().map(|t| t.id).collect::<Vec<_>>(), [kept]);

        // and the file agrees
        let mut reopened = store;
        reopened.reload().unwrap();
        assert_eq!(reopened.workspaces().count(), 1);
        assert_eq!(reopened.todos().count(), 1);
    }

    #[test]
    fn the_root_and_missing_items_cannot_be_removed() {
        let (mut store, ..) = sample();
        let root = store.root();
        assert!(store.remove_workspace(root).is_err());
        assert!(store.remove_workspace(999).is_err());
        assert!(store.remove_todo(999).is_err());
    }
}
