//! Changing the shape of the trees: inserting, moving and removing items
//!
//! Ordering only ever touches the siblings of the item that moved (decision
//! C); Python renumbered every row of the table on insert.

use rusqlite::params;

use super::{Id, Node, Result, Store, Todo, Workspace};

/// Everything a removal took away, children included, for "removed" events
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Removed {
    pub workspaces: Vec<Workspace>,
    pub todos: Vec<Todo>,
}

impl Store {
    /// Adds an item right below `sibling`, under the same parent
    pub fn insert_after(&mut self, sibling: Node, description: &str) -> Result<Node> {
        let position = self.position(sibling)? + 1;
        let node = match sibling {
            Node::Workspace(id) => {
                let parent = self.workspace_parent(id)?;
                Node::Workspace(self.add_workspace(Some(parent), description)?)
            }
            Node::Todo(id) => {
                let parent = self.todo_parent(id).ok_or(missing())?;
                Node::Todo(self.add_todo(parent, description)?)
            }
        };
        self.place(node, position)?;
        Ok(node)
    }

    /// Moves an item to `position` among its siblings (clamped), saving the
    /// new order of those siblings only
    pub fn place(&mut self, node: Node, position: usize) -> Result<()> {
        let mut order = self.siblings(node)?;
        order.retain(|&n| n != node);
        order.insert(position.min(order.len()), node);
        self.renumber(&order)
    }

    /// Swaps an item with its sibling above (`up`) or below; false at the end
    pub fn shift(&mut self, node: Node, up: bool) -> Result<bool> {
        let count = self.siblings(node)?.len();
        let position = self.position(node)?;
        let target = if up {
            position.checked_sub(1)
        } else {
            Some(position + 1).filter(|&p| p < count)
        };
        match target {
            Some(target) => self.place(node, target).map(|_| true),
            None => Ok(false),
        }
    }

    /// Deletes an item and everything under it; a workspace takes its
    /// sub-workspaces and all of their todos, like the ORM's cascades
    pub fn remove(&mut self, node: Node) -> Result<Removed> {
        let exists = match node {
            Node::Workspace(id) => self.workspace(id).is_some_and(|w| !w.is_root),
            Node::Todo(id) => self.todo(id).is_some(),
        };
        if !exists {
            return Err(missing());
        }
        let removed = self.subtree(node);
        self.delete(&removed)?;
        Ok(removed)
    }

    /// An item and everything under it
    pub fn subtree(&self, node: Node) -> Removed {
        let mut removed = Removed::default();
        self.collect(node, &mut removed);
        removed
    }

    fn collect(&self, node: Node, removed: &mut Removed) {
        match node {
            Node::Workspace(id) => {
                removed.workspaces.extend(self.workspace(id).cloned());
                for todo in self.workspace_todos(id) {
                    self.collect(Node::Todo(todo), removed);
                }
            }
            Node::Todo(id) => removed.todos.extend(self.todo(id).cloned()),
        }
        for child in self.children(node) {
            self.collect(node.like(child), removed);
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

    /// Saves `order_index = position` for every listed item whose index changes
    pub(super) fn renumber(&mut self, order: &[Node]) -> Result<()> {
        let tx = self.conn.savepoint()?;
        for (index, &node) in order.iter().enumerate() {
            let index = index as i64;
            let slot = match node {
                Node::Workspace(id) => self.workspaces.get_mut(&id).map(|w| &mut w.order_index),
                Node::Todo(id) => self.todos.get_mut(&id).map(|t| &mut t.order_index),
            };
            if let Some(slot) = slot
                && *slot != index
            {
                let sql = format!("UPDATE {} SET order_index = ?1 WHERE id = ?2", node.table());
                tx.execute(&sql, params![index, node.id()])?;
                *slot = index;
            }
        }
        tx.commit()
    }

    fn workspace_parent(&self, id: Id) -> Result<Id> {
        self.workspace(id)
            .filter(|w| !w.is_root)
            .and_then(|w| w.parent)
            .ok_or(missing())
    }

    /// An item and its siblings, in order
    pub(super) fn siblings(&self, node: Node) -> Result<Vec<Node>> {
        let ids = match node {
            Node::Workspace(id) => self.children(Node::Workspace(self.workspace_parent(id)?)),
            Node::Todo(id) => self.todo_children(self.todo_parent(id).ok_or(missing())?),
        };
        Ok(ids.into_iter().map(|id| node.like(id)).collect())
    }

    /// Where an item is among its siblings, from 0
    pub fn position(&self, node: Node) -> Result<usize> {
        (self.siblings(node)?.iter())
            .position(|&n| n == node)
            .ok_or(missing())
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
        let new = store.insert_after(Node::Todo(a), "new").unwrap();
        assert_eq!(
            names(&store, store.workspace_todos(w)),
            ["a", "new", "b", "c"]
        );
        assert_eq!(db_order(&store, new.id()), 1);
    }

    #[test]
    fn inserting_renumbers_only_the_siblings() {
        let (mut store, w, [a, b, c, b1, b2]) = sample();
        let other = store.add_workspace(None, "other").unwrap();
        let o1 = store.add_todo(TodoParent::Workspace(other), "o1").unwrap();
        let o2 = store.add_todo(TodoParent::Workspace(other), "o2").unwrap();
        let before = orders(&store, &[b1, b2, o1, o2]);

        store.insert_after(Node::Todo(a), "new").unwrap();
        assert_eq!(orders(&store, &[b1, b2, o1, o2]), before);
        assert_eq!(orders(&store, &[a, b, c]), [0, 2, 3]);
        assert_eq!(db_order(&store, c), 3);
        assert_eq!(db_order(&store, o2), 1);

        // and inserting a child only renumbers the other children
        store.insert_after(Node::Todo(b1), "b1.5").unwrap();
        assert_eq!(orders(&store, &[a, b, c, o1, o2]), [0, 2, 3, 0, 1]);
        assert_eq!(
            names(&store, store.children(Node::Todo(b))),
            ["b1", "b1.5", "b2"]
        );
        let _ = w;
    }

    #[test]
    fn workspaces_insert_among_their_siblings_only() {
        let mut store = Store::open_in_memory().unwrap();
        let a = store.add_workspace(None, "a").unwrap();
        let b = store.add_workspace(None, "b").unwrap();
        let a1 = store.add_workspace(Some(a), "a1").unwrap();
        let new = store.insert_after(Node::Workspace(a), "new").unwrap().id();
        assert_eq!(store.children(Node::Workspace(store.root())), [a, new, b]);
        assert_eq!(store.workspace(a1).unwrap().order_index, 0);
        assert_eq!(store.workspace(new).unwrap().parent, Some(store.root()));
    }

    #[test]
    fn appending_after_a_gap_still_goes_last() {
        let (mut store, w, [a, b, c, ..]) = sample();
        store.remove(Node::Todo(b)).unwrap();
        let d = store.add_todo(TodoParent::Workspace(w), "d").unwrap();
        assert_eq!(store.workspace_todos(w), [a, c, d]);
    }

    #[test]
    fn shifting_swaps_with_the_neighbour_and_stops_at_the_ends() {
        let (mut store, w, [a, b, c, ..]) = sample();
        assert!(store.shift(Node::Todo(c), true).unwrap());
        assert_eq!(store.workspace_todos(w), [a, c, b]);
        assert!(store.shift(Node::Todo(a), false).unwrap());
        assert_eq!(store.workspace_todos(w), [c, a, b]);
        assert!(!store.shift(Node::Todo(c), true).unwrap());
        assert!(!store.shift(Node::Todo(b), false).unwrap());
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
        store.shift(Node::Todo(y), true).unwrap();
        assert_eq!(store.workspace_todos(w), [y, x]);

        assert!(store.shift(Node::Workspace(a), true).unwrap());
        assert_eq!(store.children(Node::Workspace(store.root())), [a, w]);
    }

    #[test]
    fn removing_a_todo_removes_its_subtree() {
        let (mut store, w, [a, b, c, b1, b2]) = sample();
        let deep = store.add_todo(TodoParent::Todo(b1), "deep").unwrap();
        let removed = store.remove(Node::Todo(b)).unwrap();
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

        let removed = store.remove(Node::Workspace(w)).unwrap();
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
        assert!(store.remove(Node::Workspace(root)).is_err());
        assert!(store.remove(Node::Workspace(999)).is_err());
        assert!(store.remove(Node::Todo(999)).is_err());
    }
}
