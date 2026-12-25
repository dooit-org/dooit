//! Workspaces and todos, kept in memory and saved to SQLite on every change
//!
//! The tables and value encodings match the Python version (SQLAlchemy), so a
//! database can be used by either version.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use rusqlite::{Connection, OptionalExtension, Row, params};

pub type Id = i64;
pub type Result<T> = rusqlite::Result<T>;

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    pub id: Id,
    pub order_index: i64,
    pub description: String,
    pub is_root: bool,
    pub parent: Option<Id>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Todo {
    pub id: Id,
    pub order_index: i64,
    pub description: String,
    pub due: Option<NaiveDateTime>,
    pub effort: i64,
    pub recurrence: Option<TimeDelta>,
    pub urgency: i64,
    pub pending: bool,
    pub parent_workspace: Option<Id>,
    pub parent_todo: Option<Id>,
}

/// What a todo's status column shows
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Completed,
    Overdue,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Completed => "completed",
            Status::Overdue => "overdue",
        }
    }
}

impl Todo {
    pub fn is_completed(&self) -> bool {
        !self.pending
    }

    pub fn is_overdue(&self, now: NaiveDateTime) -> bool {
        self.pending && self.due.is_some_and(|due| due < now)
    }

    pub fn status(&self, now: NaiveDateTime) -> Status {
        if !self.pending {
            Status::Completed
        } else if self.is_overdue(now) {
            Status::Overdue
        } else {
            Status::Pending
        }
    }
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS workspace (
	id INTEGER NOT NULL,
	order_index INTEGER NOT NULL,
	description VARCHAR NOT NULL,
	is_root BOOLEAN NOT NULL,
	parent_workspace_id INTEGER,
	PRIMARY KEY (id),
	FOREIGN KEY(parent_workspace_id) REFERENCES workspace (id)
);
CREATE TABLE IF NOT EXISTS todo (
	id INTEGER NOT NULL,
	order_index INTEGER NOT NULL,
	description VARCHAR NOT NULL,
	due DATETIME,
	effort INTEGER NOT NULL,
	recurrence DATETIME,
	urgency INTEGER NOT NULL,
	pending BOOLEAN NOT NULL,
	parent_workspace_id INTEGER,
	parent_todo_id INTEGER,
	PRIMARY KEY (id),
	FOREIGN KEY(parent_workspace_id) REFERENCES workspace (id),
	FOREIGN KEY(parent_todo_id) REFERENCES todo (id)
);
";

pub struct Store {
    conn: Connection,
    path: Option<PathBuf>,
    workspaces: HashMap<Id, Workspace>,
    todos: HashMap<Id, Todo>,
    root: Id,
}

impl Store {
    /// Opens (or creates) the database file
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        Self::init(conn, Some(path.to_path_buf()))
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?, None)
    }

    fn init(conn: Connection, path: Option<PathBuf>) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        let mut store = Store {
            conn,
            path,
            workspaces: HashMap::new(),
            todos: HashMap::new(),
            root: 0,
        };
        store.reload()?;
        Ok(store)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Reads everything from the database again
    pub fn reload(&mut self) -> Result<()> {
        self.root = self.ensure_root()?;

        let mut stmt = self.conn.prepare(
            "SELECT id, order_index, description, is_root, parent_workspace_id FROM workspace",
        )?;
        let root = self.root;
        self.workspaces = stmt
            .query_map([], |row| workspace_from_row(row, root))?
            .map(|w| w.map(|w| (w.id, w)))
            .collect::<Result<_>>()?;

        let mut stmt = self.conn.prepare(
            "SELECT id, order_index, description, due, effort, recurrence, urgency, pending,
                    parent_workspace_id, parent_todo_id FROM todo",
        )?;
        self.todos = stmt
            .query_map([], todo_from_row)?
            .map(|t| t.map(|t| (t.id, t)))
            .collect::<Result<_>>()?;

        Ok(())
    }

    /// The invisible workspace every top-level workspace hangs off
    fn ensure_root(&self) -> Result<Id> {
        let existing = self
            .conn
            .query_row(
                "SELECT id FROM workspace WHERE is_root = 1 LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;

        if let Some(id) = existing {
            return Ok(id);
        }

        self.conn.execute(
            "INSERT INTO workspace (order_index, description, is_root, parent_workspace_id)
             VALUES (-1, '', 1, NULL)",
            [],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn root(&self) -> Id {
        self.root
    }

    pub fn workspace(&self, id: Id) -> Option<&Workspace> {
        self.workspaces.get(&id)
    }

    pub fn todo(&self, id: Id) -> Option<&Todo> {
        self.todos.get(&id)
    }

    pub fn workspaces(&self) -> impl Iterator<Item = &Workspace> {
        self.workspaces.values().filter(|w| !w.is_root)
    }

    pub fn todos(&self) -> impl Iterator<Item = &Todo> {
        self.todos.values()
    }

    /// Sub-workspaces of `parent`, in order
    pub fn child_workspaces(&self, parent: Id) -> Vec<Id> {
        let mut children: Vec<&Workspace> = self
            .workspaces
            .values()
            .filter(|w| w.parent == Some(parent) && !w.is_root)
            .collect();
        children.sort_by_key(|w| (w.order_index, w.id));
        children.into_iter().map(|w| w.id).collect()
    }

    /// Top-level todos of a workspace, in order
    pub fn workspace_todos(&self, workspace: Id) -> Vec<Id> {
        self.sorted_todos(|t| t.parent_workspace == Some(workspace) && t.parent_todo.is_none())
    }

    /// Sub-todos of a todo, in order
    pub fn child_todos(&self, todo: Id) -> Vec<Id> {
        self.sorted_todos(|t| t.parent_todo == Some(todo))
    }

    fn sorted_todos(&self, keep: impl Fn(&Todo) -> bool) -> Vec<Id> {
        let mut todos: Vec<&Todo> = self.todos.values().filter(|t| keep(t)).collect();
        todos.sort_by_key(|t| (t.order_index, t.id));
        todos.into_iter().map(|t| t.id).collect()
    }

    /// How many workspaces sit above this one (top-level is 0)
    pub fn workspace_depth(&self, id: Id) -> usize {
        let mut depth = 0;
        let mut current = self.workspace(id).and_then(|w| w.parent);
        while let Some(parent) = current {
            if parent == self.root {
                break;
            }
            depth += 1;
            current = self.workspace(parent).and_then(|w| w.parent);
        }
        depth
    }

    /// How many todos sit above this one (top-level is 0)
    pub fn todo_depth(&self, id: Id) -> usize {
        let mut depth = 0;
        let mut current = self.todo(id).and_then(|t| t.parent_todo);
        while let Some(parent) = current {
            depth += 1;
            current = self.todo(parent).and_then(|t| t.parent_todo);
        }
        depth
    }

    /// Adds a workspace at the end of `parent` (the root when `None`)
    pub fn add_workspace(&mut self, parent: Option<Id>, description: &str) -> Result<Id> {
        let parent = parent.unwrap_or(self.root);
        let order_index = self.child_workspaces(parent).len() as i64;
        self.conn.execute(
            "INSERT INTO workspace (order_index, description, is_root, parent_workspace_id)
             VALUES (?1, ?2, 0, ?3)",
            params![order_index, description, parent],
        )?;
        let id = self.conn.last_insert_rowid();
        self.workspaces.insert(
            id,
            Workspace {
                id,
                order_index,
                description: description.to_string(),
                is_root: false,
                parent: Some(parent),
            },
        );
        Ok(id)
    }

    /// Adds a todo at the end of a workspace or of another todo
    pub fn add_todo(&mut self, parent: TodoParent, description: &str) -> Result<Id> {
        let (workspace, todo, order_index) = match parent {
            TodoParent::Workspace(w) => (Some(w), None, self.workspace_todos(w).len()),
            TodoParent::Todo(t) => (None, Some(t), self.child_todos(t).len()),
        };
        let todo = Todo {
            id: 0,
            order_index: order_index as i64,
            description: description.to_string(),
            due: None,
            effort: 0,
            recurrence: None,
            urgency: 1,
            pending: true,
            parent_workspace: workspace,
            parent_todo: todo,
        };
        self.conn.execute(
            "INSERT INTO todo (order_index, description, due, effort, recurrence, urgency,
                               pending, parent_workspace_id, parent_todo_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                todo.order_index,
                todo.description,
                todo.due.map(encode_datetime),
                todo.effort,
                todo.recurrence.map(encode_interval),
                todo.urgency,
                todo.pending,
                todo.parent_workspace,
                todo.parent_todo,
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        self.todos.insert(id, Todo { id, ..todo });
        Ok(id)
    }

    /// Saves every field of a todo
    pub fn save_todo(&mut self, todo: Todo) -> Result<()> {
        self.conn.execute(
            "UPDATE todo SET order_index = ?1, description = ?2, due = ?3, effort = ?4,
                    recurrence = ?5, urgency = ?6, pending = ?7, parent_workspace_id = ?8,
                    parent_todo_id = ?9
             WHERE id = ?10",
            params![
                todo.order_index,
                todo.description,
                todo.due.map(encode_datetime),
                todo.effort,
                todo.recurrence.map(encode_interval),
                todo.urgency,
                todo.pending,
                todo.parent_workspace,
                todo.parent_todo,
                todo.id,
            ],
        )?;
        self.todos.insert(todo.id, todo);
        Ok(())
    }

    /// Saves every field of a workspace
    pub fn save_workspace(&mut self, workspace: Workspace) -> Result<()> {
        self.conn.execute(
            "UPDATE workspace SET order_index = ?1, description = ?2, parent_workspace_id = ?3
             WHERE id = ?4",
            params![
                workspace.order_index,
                workspace.description,
                workspace.parent,
                workspace.id
            ],
        )?;
        self.workspaces.insert(workspace.id, workspace);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoParent {
    Workspace(Id),
    Todo(Id),
}

fn workspace_from_row(row: &Row, root: Id) -> Result<Workspace> {
    let id: Id = row.get(0)?;
    let is_root: bool = row.get(3)?;
    let parent: Option<Id> = row.get(4)?;
    Ok(Workspace {
        id,
        order_index: row.get(1)?,
        description: row.get(2)?,
        is_root,
        // Python reparents parentless workspaces to the root when saving them
        parent: if is_root { None } else { parent.or(Some(root)) },
    })
}

fn todo_from_row(row: &Row) -> Result<Todo> {
    let due: Option<String> = row.get(3)?;
    let recurrence: Option<String> = row.get(5)?;
    Ok(Todo {
        id: row.get(0)?,
        order_index: row.get(1)?,
        description: row.get(2)?,
        due: due.as_deref().and_then(decode_datetime),
        effort: row.get(4)?,
        recurrence: recurrence.as_deref().and_then(decode_interval),
        urgency: row.get(6)?,
        pending: row.get(7)?,
        parent_workspace: row.get(8)?,
        parent_todo: row.get(9)?,
    })
}

/// SQLAlchemy's SQLite datetime format
pub fn encode_datetime(value: NaiveDateTime) -> String {
    value.format("%Y-%m-%d %H:%M:%S%.6f").to_string()
}

pub fn decode_datetime(value: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S"))
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M"))
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()
                .map(|d| d.and_hms_opt(0, 0, 0).unwrap())
        })
}

fn epoch() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(1970, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
}

/// SQLAlchemy stores intervals on SQLite as a datetime counted from the epoch
pub fn encode_interval(value: TimeDelta) -> String {
    encode_datetime(epoch() + value)
}

pub fn decode_interval(value: &str) -> Option<TimeDelta> {
    decode_datetime(value).map(|dt| dt - epoch())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_derived_like_python() {
        let now = decode_datetime("2026-12-25 10:30:00.000000").unwrap();
        let mut store = Store::open_in_memory().unwrap();
        let ws = store.add_workspace(None, "w").unwrap();
        let id = store.add_todo(TodoParent::Workspace(ws), "t").unwrap();
        let mut todo = store.todo(id).unwrap().clone();

        assert_eq!(todo.status(now), Status::Pending);
        todo.due = Some(now + TimeDelta::minutes(1));
        assert_eq!(todo.status(now), Status::Pending);
        todo.due = Some(now - TimeDelta::minutes(1));
        assert_eq!(todo.status(now), Status::Overdue);
        // completed wins over overdue
        todo.pending = false;
        assert_eq!(todo.status(now), Status::Completed);
    }

    #[test]
    fn datetimes_round_trip_in_sqlalchemy_format() {
        let dt = decode_datetime("2025-08-19 12:22:53.181727").unwrap();
        assert_eq!(encode_datetime(dt), "2025-08-19 12:22:53.181727");

        let midnight = decode_datetime("2025-01-01 00:00:00.000000").unwrap();
        assert_eq!(encode_datetime(midnight), "2025-01-01 00:00:00.000000");
    }

    #[test]
    fn intervals_are_stored_relative_to_the_epoch() {
        assert_eq!(
            encode_interval(TimeDelta::days(1)),
            "1970-01-02 00:00:00.000000"
        );
        assert_eq!(
            decode_interval("1970-01-13 00:00:00.000000"),
            Some(TimeDelta::days(12))
        );
    }

    #[test]
    fn a_new_database_gets_a_root_workspace() {
        let store = Store::open_in_memory().unwrap();
        let root = store.workspace(store.root()).unwrap();
        assert!(root.is_root);
        assert_eq!(store.workspaces().count(), 0);
    }

    #[test]
    fn children_come_back_in_order() {
        let mut store = Store::open_in_memory().unwrap();
        let a = store.add_workspace(None, "a").unwrap();
        let b = store.add_workspace(None, "b").unwrap();
        let child = store.add_workspace(Some(a), "child").unwrap();

        assert_eq!(store.child_workspaces(store.root()), vec![a, b]);
        assert_eq!(store.child_workspaces(a), vec![child]);
        assert_eq!(store.workspace_depth(child), 1);
    }

    #[test]
    fn data_survives_reopening_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dooit.db");
        {
            let mut store = Store::open(&path).unwrap();
            let w = store.add_workspace(None, "Work").unwrap();
            let t = store.add_todo(TodoParent::Workspace(w), "Ship").unwrap();
            let mut todo = store.todo(t).unwrap().clone();
            todo.recurrence = Some(TimeDelta::days(7));
            todo.due = decode_datetime("2025-01-31 14:30:00");
            store.save_todo(todo).unwrap();
        }

        let store = Store::open(&path).unwrap();
        let w = store.child_workspaces(store.root())[0];
        let t = store.workspace_todos(w)[0];
        let todo = store.todo(t).unwrap();
        assert_eq!(todo.description, "Ship");
        assert_eq!(todo.recurrence, Some(TimeDelta::days(7)));
        assert_eq!(todo.due, decode_datetime("2025-01-31 14:30:00"));
    }

    #[test]
    fn parentless_workspaces_count_as_top_level() {
        let store = Store::open_in_memory().unwrap();
        store
            .conn()
            .execute(
                "INSERT INTO workspace (order_index, description, is_root) VALUES (0, 'orphan', 0)",
                [],
            )
            .unwrap();
        let mut store = store;
        store.reload().unwrap();
        assert_eq!(store.child_workspaces(store.root()).len(), 1);
    }
}
