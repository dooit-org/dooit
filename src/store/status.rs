//! Changing a todo's fields by the rules: completion propagation and
//! recurrence (decision B), urgency limits
//!
//! - Completing a todo completes all its descendants.
//! - A pending todo makes every ancestor pending.
//! - Completing the last pending child completes its parent, recursively.
//! - Setting a todo pending when none of its children is pending sets its
//!   children pending, and so on down, so a pending todo never has only
//!   completed children.
//! - Recurring todos don't complete: they stay pending and `due += recurrence`
//!   (so finishing every step of a recurring checklist starts the next one
//!   with its steps pending again). A recurring todo always has a due date.
//!
//! Python did this with SQLAlchemy hooks that only reached one level, and its
//! bulk updates fired no events; here every changed field is reported.

use chrono::NaiveDateTime;

use super::{Id, Node, Result, Store, TodoField};

/// One field of one todo that a change touched, for "field changed" events
#[derive(Clone, Debug, PartialEq)]
pub struct FieldChange {
    pub id: Id,
    pub old: TodoField,
    pub new: TodoField,
}

type Changes = Vec<FieldChange>;

impl Store {
    /// Changes one field of a todo and applies the rules; returns every field
    /// that actually changed, on this todo or others
    ///
    /// Setting a recurrence makes the todo pending, like Python.
    pub fn change_todo(
        &mut self,
        id: Id,
        value: TodoField,
        now: NaiveDateTime,
    ) -> Result<Vec<FieldChange>> {
        if self.todo(id).is_none() {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        let mut changes = Changes::new();
        match value {
            TodoField::Pending(pending) => self.set_status(id, pending, now, &mut changes)?,
            TodoField::Urgency(urgency) => {
                self.write(id, TodoField::Urgency(urgency.clamp(1, 4)), &mut changes)?
            }
            TodoField::Recurrence(recurrence) => {
                self.write(id, TodoField::Recurrence(recurrence), &mut changes)?;
                if recurrence.is_some() {
                    self.reopen(id, &mut changes)?;
                }
            }
            other => self.write(id, other, &mut changes)?,
        }

        if let Some(todo) = self.todo(id)
            && todo.recurrence.is_some()
            && todo.due.is_none()
        {
            self.write(id, TodoField::Due(Some(now)), &mut changes)?;
        }
        Ok(changes)
    }

    /// Completes a pending todo or reopens a completed one
    pub fn toggle_complete(&mut self, id: Id, now: NaiveDateTime) -> Result<Vec<FieldChange>> {
        let Some(todo) = self.todo(id) else {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        };
        let pending = todo.pending;
        self.change_todo(id, TodoField::Pending(!pending), now)
    }

    /// Makes the ancestors of a new (pending) todo pending
    pub fn reopen_ancestors(&mut self, id: Id) -> Result<Vec<FieldChange>> {
        let mut changes = Changes::new();
        self.mark_ancestors_pending(id, &mut changes)?;
        Ok(changes)
    }

    fn set_status(
        &mut self,
        id: Id,
        pending: bool,
        now: NaiveDateTime,
        changes: &mut Changes,
    ) -> Result<()> {
        let Some(todo) = self.todo(id) else {
            return Ok(());
        };
        if !pending && let Some(recurrence) = todo.recurrence {
            let due = todo.due.unwrap_or(now) + recurrence;
            self.write(id, TodoField::Due(Some(due)), changes)?;
            return self.reopen(id, changes);
        }

        if pending {
            self.reopen(id, changes)
        } else {
            self.complete(id, now, changes)
        }
    }

    fn reopen(&mut self, id: Id, changes: &mut Changes) -> Result<()> {
        self.reopen_down(id, changes)?;
        self.mark_ancestors_pending(id, changes)
    }

    fn reopen_down(&mut self, id: Id, changes: &mut Changes) -> Result<()> {
        self.write(id, TodoField::Pending(true), changes)?;
        let children = self.children(Node::Todo(id));
        if children.iter().all(|&c| self.is_completed(c)) {
            for child in children {
                self.reopen_down(child, changes)?;
            }
        }
        Ok(())
    }

    fn mark_ancestors_pending(&mut self, id: Id, changes: &mut Changes) -> Result<()> {
        let mut current = self.todo(id).and_then(|t| t.parent_todo);
        while let Some(parent) = current {
            self.write(parent, TodoField::Pending(true), changes)?;
            current = self.todo(parent).and_then(|t| t.parent_todo);
        }
        Ok(())
    }

    fn complete(&mut self, id: Id, now: NaiveDateTime, changes: &mut Changes) -> Result<()> {
        self.complete_down(id, changes)?;

        let parent = self.todo(id).and_then(|t| t.parent_todo);
        if let Some(parent) = parent
            && !self.is_completed(parent)
            && self
                .children(Node::Todo(parent))
                .iter()
                .all(|&c| self.is_completed(c))
        {
            self.set_status(parent, false, now, changes)?;
        }
        Ok(())
    }

    /// Descendants complete whether or not they recur, so a completed todo
    /// never hides pending work
    fn complete_down(&mut self, id: Id, changes: &mut Changes) -> Result<()> {
        self.write(id, TodoField::Pending(false), changes)?;
        for child in self.children(Node::Todo(id)) {
            self.complete_down(child, changes)?;
        }
        Ok(())
    }

    fn is_completed(&self, id: Id) -> bool {
        self.todo(id).is_some_and(|t| t.is_completed())
    }

    /// Saves a field if it differs, recording the change
    fn write(&mut self, id: Id, value: TodoField, changes: &mut Changes) -> Result<()> {
        let Some(todo) = self.todo(id) else {
            return Ok(());
        };
        if value.read(todo) == value {
            return Ok(());
        }
        let old = self.set_todo_field(id, value.clone())?;
        changes.push(FieldChange {
            id,
            old,
            new: value,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;
    use crate::store::{TodoParent, decode_datetime};

    fn now() -> NaiveDateTime {
        decode_datetime("2026-12-25 10:30:00").unwrap()
    }

    /// A chain root > mid > leaf, with a sibling next to mid and one next to leaf:
    ///
    /// ```text
    /// root
    ///   mid
    ///     leaf
    ///     leaf2
    ///   mid2
    /// ```
    struct Tree {
        store: Store,
        root: Id,
        mid: Id,
        mid2: Id,
        leaf: Id,
        leaf2: Id,
    }

    fn tree() -> Tree {
        let mut store = Store::open_in_memory().unwrap();
        let w = store.add_workspace(None, "w").unwrap();
        let root = store.add_todo(TodoParent::Workspace(w), "root").unwrap();
        let mid = store.add_todo(TodoParent::Todo(root), "mid").unwrap();
        let mid2 = store.add_todo(TodoParent::Todo(root), "mid2").unwrap();
        let leaf = store.add_todo(TodoParent::Todo(mid), "leaf").unwrap();
        let leaf2 = store.add_todo(TodoParent::Todo(mid), "leaf2").unwrap();
        Tree {
            store,
            root,
            mid,
            mid2,
            leaf,
            leaf2,
        }
    }

    impl Tree {
        fn pending(&self, id: Id) -> bool {
            self.store.todo(id).unwrap().pending
        }

        /// Pending flags of root, mid, mid2, leaf, leaf2
        fn flags(&self) -> [bool; 5] {
            [self.root, self.mid, self.mid2, self.leaf, self.leaf2].map(|id| self.pending(id))
        }

        fn set(&mut self, id: Id, pending: bool) -> Vec<FieldChange> {
            self.store
                .change_todo(id, TodoField::Pending(pending), now())
                .unwrap()
        }

        /// Sets flags directly, without the rules
        fn force(&mut self, id: Id, pending: bool) {
            self.store
                .set_todo_field(id, TodoField::Pending(pending))
                .unwrap();
        }
    }

    #[test]
    fn completing_a_todo_completes_every_descendant() {
        let mut t = tree();
        t.set(t.root, false);
        assert_eq!(t.flags(), [false; 5]);
    }

    #[test]
    fn a_pending_descendant_makes_every_ancestor_pending() {
        let mut t = tree();
        t.set(t.root, false);
        t.set(t.leaf, true);
        // leaf2 stays completed; mid and root reopen; mid2 is untouched
        assert_eq!(t.flags(), [true, true, false, true, false]);
    }

    #[test]
    fn completing_the_last_pending_child_completes_ancestors_recursively() {
        let mut t = tree();
        t.set(t.mid2, false);
        t.set(t.leaf, false);
        assert_eq!(t.flags(), [true, true, false, false, true]);

        let changes = t.set(t.leaf2, false);
        assert_eq!(t.flags(), [false; 5]);
        // the leaf, then mid, then root
        let ids: Vec<Id> = changes.iter().map(|c| c.id).collect();
        assert_eq!(ids, [t.leaf2, t.mid, t.root]);
        assert_eq!(changes[0].old, TodoField::Pending(true));
        assert_eq!(changes[0].new, TodoField::Pending(false));
    }

    #[test]
    fn completing_a_child_with_pending_siblings_leaves_the_parent_pending() {
        let mut t = tree();
        t.set(t.leaf, false);
        assert_eq!(t.flags(), [true, true, true, false, true]);
    }

    #[test]
    fn reopening_a_todo_with_no_pending_children_reopens_them_all_the_way_down() {
        let mut t = tree();
        t.set(t.root, false);
        t.set(t.root, true);
        assert_eq!(t.flags(), [true; 5]);
    }

    #[test]
    fn reopening_a_todo_with_a_pending_child_leaves_its_children_alone() {
        let mut t = tree();
        t.force(t.root, false);
        t.force(t.mid, false);
        t.force(t.leaf, false);
        // mid2, leaf2 pending
        t.set(t.root, true);
        assert_eq!(t.flags(), [true, false, true, false, true]);
    }

    #[test]
    fn toggling_flips_the_status_with_propagation() {
        let mut t = tree();
        t.store.toggle_complete(t.mid, now()).unwrap();
        assert_eq!(t.flags(), [true, false, true, false, false]);
        t.store.toggle_complete(t.mid, now()).unwrap();
        assert_eq!(t.flags(), [true; 5]);
    }

    #[test]
    fn an_unchanged_value_reports_no_change() {
        let mut t = tree();
        assert!(t.set(t.leaf, true).is_empty());
        let changes = t
            .store
            .change_todo(t.leaf, TodoField::Urgency(1), now())
            .unwrap();
        assert!(changes.is_empty());
    }

    #[test]
    fn urgency_is_clamped_to_one_through_four() {
        let mut t = tree();
        let changes = t
            .store
            .change_todo(t.leaf, TodoField::Urgency(9), now())
            .unwrap();
        assert_eq!(changes[0].new, TodoField::Urgency(4));
        t.store
            .change_todo(t.leaf, TodoField::Urgency(0), now())
            .unwrap();
        assert_eq!(t.store.todo(t.leaf).unwrap().urgency, 1);
    }

    #[test]
    fn recurring_todos_stay_pending_and_move_their_due_date() {
        let mut t = tree();
        let due = decode_datetime("2026-12-20 09:00:00").unwrap();
        t.store
            .change_todo(t.mid2, TodoField::Due(Some(due)), now())
            .unwrap();
        t.store
            .change_todo(
                t.mid2,
                TodoField::Recurrence(Some(TimeDelta::days(7))),
                now(),
            )
            .unwrap();

        let changes = t.set(t.mid2, false);
        let todo = t.store.todo(t.mid2).unwrap();
        assert!(todo.pending);
        assert_eq!(todo.due, Some(due + TimeDelta::days(7)));
        assert_eq!(
            changes,
            [FieldChange {
                id: t.mid2,
                old: TodoField::Due(Some(due)),
                new: TodoField::Due(Some(due + TimeDelta::days(7))),
            }]
        );
        // the parent doesn't complete
        assert!(t.pending(t.root));
    }

    #[test]
    fn a_recurring_parent_restarts_when_its_last_child_completes() {
        let mut t = tree();
        t.store
            .change_todo(
                t.mid,
                TodoField::Recurrence(Some(TimeDelta::days(1))),
                now(),
            )
            .unwrap();
        // a recurrence with no due date makes it due now
        assert_eq!(t.store.todo(t.mid).unwrap().due, Some(now()));

        t.set(t.leaf, false);
        t.set(t.leaf2, false);
        let mid = t.store.todo(t.mid).unwrap();
        assert!(mid.pending);
        assert_eq!(mid.due, Some(now() + TimeDelta::days(1)));
        // its steps start over; root never completed
        assert_eq!(t.flags(), [true; 5]);
    }

    #[test]
    fn completing_an_ancestor_completes_recurring_descendants_too() {
        let mut t = tree();
        t.store
            .change_todo(
                t.leaf,
                TodoField::Recurrence(Some(TimeDelta::days(1))),
                now(),
            )
            .unwrap();
        t.set(t.root, false);
        assert_eq!(t.flags(), [false; 5]);
    }

    #[test]
    fn setting_a_recurrence_reopens_the_todo_with_propagation() {
        let mut t = tree();
        t.set(t.root, false);
        t.store
            .change_todo(
                t.leaf,
                TodoField::Recurrence(Some(TimeDelta::days(1))),
                now(),
            )
            .unwrap();
        assert_eq!(t.flags(), [true, true, false, true, false]);
    }

    #[test]
    fn a_new_child_reopens_its_ancestors() {
        let mut t = tree();
        t.set(t.root, false);
        let new = t.store.add_todo(TodoParent::Todo(t.leaf), "new").unwrap();
        t.store.reopen_ancestors(new).unwrap();
        assert_eq!(t.flags(), [true, true, false, true, false]);
    }

    #[test]
    fn changes_are_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dooit.db");
        let mut store = Store::open(&path).unwrap();
        let w = store.add_workspace(None, "w").unwrap();
        let a = store.add_todo(TodoParent::Workspace(w), "a").unwrap();
        let b = store.add_todo(TodoParent::Todo(a), "b").unwrap();
        store.toggle_complete(a, now()).unwrap();
        drop(store);

        let store = Store::open(&path).unwrap();
        assert!(!store.todo(a).unwrap().pending);
        assert!(!store.todo(b).unwrap().pending);
    }
}
