//! Sorting an item's siblings, saved as their new order
//!
//! Only the siblings of the chosen item are reordered (decision C). Each
//! field sorts ascending with empty values last, like Python's
//! `ORDER BY field NULLS LAST`; ties keep their current order.

use std::cmp::Ordering;

use chrono::NaiveDateTime;

use super::structure::missing;
use super::{Id, Result, Store, Todo};

/// What the sort bar offers, in its order
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    /// Flips the current order
    Reverse,
    Description,
    Due,
    Effort,
    Recurrence,
    Urgency,
    /// Pending first, then by due date (none last), then the current order
    Pending,
}

/// The todo sort options: `reverse`, then Python's comparable todo fields
pub const TODO_SORT_KEYS: [SortKey; 7] = [
    SortKey::Reverse,
    SortKey::Description,
    SortKey::Due,
    SortKey::Effort,
    SortKey::Recurrence,
    SortKey::Urgency,
    SortKey::Pending,
];

/// The workspace sort options
pub const WORKSPACE_SORT_KEYS: [SortKey; 2] = [SortKey::Reverse, SortKey::Description];

impl SortKey {
    pub fn name(self) -> &'static str {
        match self {
            SortKey::Reverse => "reverse",
            SortKey::Description => "description",
            SortKey::Due => "due",
            SortKey::Effort => "effort",
            SortKey::Recurrence => "recurrence",
            SortKey::Urgency => "urgency",
            SortKey::Pending => "pending",
        }
    }

    pub fn from_name(name: &str) -> Option<SortKey> {
        TODO_SORT_KEYS.into_iter().find(|k| k.name() == name)
    }

    /// How two todos compare by this key (`Reverse` has no comparison)
    fn compare(self, a: &Todo, b: &Todo) -> Ordering {
        match self {
            SortKey::Reverse => Ordering::Equal,
            SortKey::Description => a.description.cmp(&b.description),
            SortKey::Due => nulls_last(a.due, b.due),
            SortKey::Effort => a.effort.cmp(&b.effort),
            SortKey::Recurrence => nulls_last(a.recurrence, b.recurrence),
            SortKey::Urgency => a.urgency.cmp(&b.urgency),
            SortKey::Pending => {
                let key = |t: &Todo| (!t.pending, t.due.unwrap_or(NaiveDateTime::MAX));
                key(a).cmp(&key(b))
            }
        }
    }
}

fn nulls_last<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

impl Store {
    /// Sorts a todo and its siblings by `key`, saving their new order
    pub fn sort_todo_siblings(&mut self, id: Id, key: SortKey) -> Result<()> {
        let parent = self.todo_parent(id).ok_or(missing())?;
        let mut order = self.todo_children(parent);
        if key == SortKey::Reverse {
            order.reverse();
        } else {
            // a stable sort, so ties keep their current order
            order.sort_by(|&a, &b| match (self.todo(a), self.todo(b)) {
                (Some(a), Some(b)) => key.compare(a, b),
                _ => Ordering::Equal,
            });
        }
        self.renumber_todos(&order)
    }

    /// Sorts a workspace and its siblings, saving their new order
    ///
    /// Workspaces only sort by description (or reverse); other keys keep the
    /// order.
    pub fn sort_workspace_siblings(&mut self, id: Id, key: SortKey) -> Result<()> {
        let parent = self.workspace_parent(id)?;
        let mut order = self.child_workspaces(parent);
        match key {
            SortKey::Reverse => order.reverse(),
            SortKey::Description => {
                order.sort_by(|&a, &b| match (self.workspace(a), self.workspace(b)) {
                    (Some(a), Some(b)) => a.description.cmp(&b.description),
                    _ => Ordering::Equal,
                });
            }
            _ => return Ok(()),
        }
        self.renumber_workspaces(&order)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;
    use crate::store::{TodoField, TodoParent};

    fn date(day: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 1, day)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
    }

    /// Todos a..e in workspace w, with every field set so each key gives a
    /// different order; plus a child of `a` that must not move
    fn sample() -> (Store, Id, Vec<Id>, Id) {
        let mut store = Store::open_in_memory().unwrap();
        let w = store.add_workspace(None, "w").unwrap();
        // description, due day, effort, recurrence days, urgency, pending
        type Fields = (&'static str, Option<u32>, i64, Option<i64>, i64, bool);
        let rows: [Fields; 5] = [
            ("delta", Some(3), 2, None, 2, true),
            ("Bravo", None, 5, Some(7), 1, false),
            ("alpha", Some(1), 0, Some(1), 4, true),
            ("charlie", Some(2), 2, None, 3, false),
            ("echo", None, 1, Some(3), 2, true),
        ];
        let ids: Vec<Id> = rows
            .iter()
            .map(|&(name, due, effort, recurrence, urgency, pending)| {
                let id = store.add_todo(TodoParent::Workspace(w), name).unwrap();
                let fields = [
                    TodoField::Due(due.map(date)),
                    TodoField::Effort(effort),
                    TodoField::Recurrence(recurrence.map(TimeDelta::days)),
                    TodoField::Urgency(urgency),
                    TodoField::Pending(pending),
                ];
                for field in fields {
                    store.set_todo_field(id, field).unwrap();
                }
                id
            })
            .collect();
        let child = store.add_todo(TodoParent::Todo(ids[0]), "child").unwrap();
        (store, w, ids, child)
    }

    fn sorted(key: SortKey) -> Vec<String> {
        let (mut store, w, ids, child) = sample();
        store.sort_todo_siblings(ids[2], key).unwrap();
        assert_eq!(store.todo(child).unwrap().order_index, 0);
        // saved, not just in memory
        store.reload().unwrap();
        store
            .workspace_todos(w)
            .into_iter()
            .map(|id| store.todo(id).unwrap().description.clone())
            .collect()
    }

    #[test]
    fn reverse_flips_the_current_order() {
        assert_eq!(
            sorted(SortKey::Reverse),
            ["echo", "charlie", "alpha", "Bravo", "delta"]
        );
    }

    #[test]
    fn description_sorts_by_code_point_like_sqlite() {
        assert_eq!(
            sorted(SortKey::Description),
            ["Bravo", "alpha", "charlie", "delta", "echo"]
        );
    }

    #[test]
    fn due_puts_todos_without_a_date_last() {
        assert_eq!(
            sorted(SortKey::Due),
            ["alpha", "charlie", "delta", "Bravo", "echo"]
        );
    }

    #[test]
    fn effort_sorts_ascending_and_keeps_ties_in_order() {
        assert_eq!(
            sorted(SortKey::Effort),
            ["alpha", "echo", "delta", "charlie", "Bravo"]
        );
    }

    #[test]
    fn recurrence_puts_todos_without_one_last() {
        assert_eq!(
            sorted(SortKey::Recurrence),
            ["alpha", "echo", "Bravo", "delta", "charlie"]
        );
    }

    #[test]
    fn urgency_sorts_ascending() {
        assert_eq!(
            sorted(SortKey::Urgency),
            ["Bravo", "delta", "echo", "charlie", "alpha"]
        );
    }

    #[test]
    fn pending_puts_pending_first_then_by_due_then_by_order() {
        assert_eq!(
            sorted(SortKey::Pending),
            ["alpha", "delta", "echo", "charlie", "Bravo"]
        );
    }

    #[test]
    fn sorting_children_leaves_the_top_level_alone() {
        let (mut store, w, ids, _) = sample();
        let second = store.add_todo(TodoParent::Todo(ids[0]), "a child").unwrap();
        store
            .sort_todo_siblings(second, SortKey::Description)
            .unwrap();
        let names: Vec<String> = store
            .child_todos(ids[0])
            .into_iter()
            .map(|id| store.todo(id).unwrap().description.clone())
            .collect();
        assert_eq!(names, ["a child", "child"]);
        assert_eq!(store.workspace_todos(w), ids);
    }

    #[test]
    fn workspaces_sort_by_description_or_reverse() {
        let mut store = Store::open_in_memory().unwrap();
        let names = ["home", "Work", "errands"];
        let ids: Vec<Id> = names
            .iter()
            .map(|n| store.add_workspace(None, n).unwrap())
            .collect();
        let sub = store.add_workspace(Some(ids[0]), "sub").unwrap();
        let root = store.root();
        let names_now = |store: &Store| -> Vec<String> {
            store
                .child_workspaces(root)
                .into_iter()
                .map(|id| store.workspace(id).unwrap().description.clone())
                .collect()
        };

        store
            .sort_workspace_siblings(ids[0], SortKey::Reverse)
            .unwrap();
        assert_eq!(names_now(&store), ["errands", "Work", "home"]);
        store
            .sort_workspace_siblings(ids[0], SortKey::Description)
            .unwrap();
        assert_eq!(names_now(&store), ["Work", "errands", "home"]);
        store.sort_workspace_siblings(ids[0], SortKey::Due).unwrap();
        assert_eq!(names_now(&store), ["Work", "errands", "home"]);
        assert_eq!(store.workspace(sub).unwrap().order_index, 0);
    }

    #[test]
    fn names_round_trip() {
        for key in TODO_SORT_KEYS {
            assert_eq!(SortKey::from_name(key.name()), Some(key));
        }
        assert_eq!(SortKey::from_name("status"), None);
    }
}
