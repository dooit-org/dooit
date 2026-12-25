//! Workspaces and todos, kept in memory and saved to SQLite on every change
//!
//! The tables and value encodings match the Python version (SQLAlchemy), so a
//! database can be used by either version.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use rusqlite::{Connection, OptionalExtension, Row, params};

mod copy;
mod file;
mod lives;
mod sort;
mod status;
mod structure;

pub use copy::{TodoCopy, WorkspaceCopy};
pub use lives::Life;
pub use sort::{SortKey, WORKSPACE_SORT_KEYS};
pub use status::FieldChange;
pub use structure::Removed;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::IntoStaticStr, strum::VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum Status {
    Pending,
    Completed,
    Overdue,
}

impl Status {
    pub fn name(self) -> &'static str {
        self.into()
    }
}

impl Todo {
    /// What it hangs off: its parent todo, else its workspace
    pub fn parent(&self) -> Option<TodoParent> {
        match (self.parent_todo, self.parent_workspace) {
            (Some(t), _) => Some(TodoParent::Todo(t)),
            (None, Some(w)) => Some(TodoParent::Workspace(w)),
            (None, None) => None,
        }
    }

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
    /// SQLite's `data_version` when the store last read the file: it changes
    /// only when another connection commits, so the store's own writes never
    /// look like outside changes
    data_version: i64,
    /// The file at `path` as last seen, to notice it being replaced
    file: file::Watch,
    lives: lives::Lives,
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
            data_version: 0,
            file: file::Watch::default(),
            lives: lives::Lives::default(),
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
    ///
    /// Done in one transaction, so another program's changes come in whole.
    pub fn reload(&mut self) -> Result<()> {
        self.conn.execute_batch("SAVEPOINT reload")?;
        match self.read_all() {
            Ok(()) => self.conn.execute_batch("RELEASE reload"),
            Err(error) => {
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO reload; RELEASE reload");
                Err(error)
            }
        }
    }

    fn read_all(&mut self) -> Result<()> {
        let root = self.ensure_root()?;

        let mut stmt = self.conn.prepare(
            "SELECT id, order_index, description, is_root, parent_workspace_id FROM workspace",
        )?;
        let workspaces = stmt
            .query_map([], |row| workspace_from_row(row, root))?
            .map(|w| w.map(|w| (w.id, w)))
            .collect::<Result<_>>()?;

        let mut stmt = self.conn.prepare(
            "SELECT id, order_index, description, due, effort, recurrence, urgency, pending,
                    parent_workspace_id, parent_todo_id FROM todo",
        )?;
        let todos = stmt
            .query_map([], todo_from_row)?
            .map(|t| t.map(|t| (t.id, t)))
            .collect::<Result<_>>()?;

        // still inside the transaction, so it matches what was just read
        self.data_version = self.read_data_version()?;
        self.file.seen(&self.conn, self.path.as_deref())?;
        self.lives
            .reloaded(&self.todos, &todos, &self.workspaces, &workspaces);
        self.root = root;
        self.workspaces = workspaces;
        self.todos = todos;
        Ok(())
    }

    /// Whether another program changed the database since the store last
    /// read it; the store's own writes don't count. `reload` reads the
    /// changes.
    ///
    /// Another program's commits show in SQLite's `data_version`. A file
    /// *replaced* at the path (a sync tool renaming its copy over it, say)
    /// doesn't: the connection still has the old file open. So the file at
    /// the path is checked too, and when it's a different file the store
    /// opens it, ready for `reload`.
    pub fn changed_elsewhere(&mut self) -> Result<bool> {
        if self.read_data_version()? != self.data_version {
            return Ok(true);
        }
        let Some(path) = self.path.clone() else {
            return Ok(false);
        };
        if !self.file.replaced(&self.conn, &path)? {
            return Ok(false);
        }
        let conn = Connection::open(&path)?;
        conn.execute_batch(SCHEMA)?;
        self.conn = conn;
        Ok(true)
    }

    fn read_data_version(&self) -> Result<i64> {
        self.conn
            .query_row("PRAGMA data_version", [], |row| row.get(0))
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

    /// The items directly under `node` in its own tree, in order: a
    /// workspace's sub-workspaces or a todo's sub-todos
    pub fn children(&self, node: Node) -> Vec<Id> {
        match node {
            Node::Workspace(id) => ordered(
                self.workspaces
                    .values()
                    .filter(|w| w.parent == Some(id))
                    .map(|w| (w.order_index, w.id)),
            ),
            Node::Todo(id) => self.todo_children(TodoParent::Todo(id)),
        }
    }

    /// Top-level todos of a workspace, in order
    pub fn workspace_todos(&self, workspace: Id) -> Vec<Id> {
        self.todo_children(TodoParent::Workspace(workspace))
    }

    /// The todos directly under a workspace or a todo, in order
    pub fn todo_children(&self, parent: TodoParent) -> Vec<Id> {
        ordered(
            self.todos
                .values()
                .filter(|t| t.parent() == Some(parent))
                .map(|t| (t.order_index, t.id)),
        )
    }

    /// The item one level up in its own tree; `None` at the top
    pub fn parent(&self, node: Node) -> Option<Node> {
        match node {
            Node::Workspace(id) => self
                .workspace(id)?
                .parent
                .filter(|&p| p != self.root)
                .map(Node::Workspace),
            Node::Todo(id) => self.todo(id)?.parent_todo.map(Node::Todo),
        }
    }

    /// An item's description, empty if it's gone
    pub fn description(&self, node: Node) -> &str {
        match node {
            Node::Workspace(id) => self.workspace(id).map(|w| w.description.as_str()),
            Node::Todo(id) => self.todo(id).map(|t| t.description.as_str()),
        }
        .unwrap_or("")
    }

    /// What a todo hangs off
    pub fn todo_parent(&self, id: Id) -> Option<TodoParent> {
        self.todo(id)?.parent()
    }

    /// The workspace whose todo tree shows this todo
    pub fn todo_workspace(&self, id: Id) -> Option<Id> {
        let mut todo = self.todo(id)?;
        while let Some(parent) = todo.parent_todo {
            todo = self.todo(parent)?;
        }
        todo.parent_workspace
    }

    /// Adds a workspace at the end of `parent` (the root when `None`)
    pub fn add_workspace(&mut self, parent: Option<Id>, description: &str) -> Result<Id> {
        let parent = parent.unwrap_or(self.root);
        // after the last sibling: not the count, as deleting leaves gaps
        let order_index = (self.workspaces.values())
            .filter(|w| w.parent == Some(parent))
            .map(|w| w.order_index + 1)
            .max()
            .unwrap_or(0);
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
        let (workspace, todo) = match parent {
            TodoParent::Workspace(w) => (Some(w), None),
            TodoParent::Todo(t) => (None, Some(t)),
        };
        // after the last sibling, as for workspaces
        let order_index = (self.todos.values())
            .filter(|t| t.parent() == Some(parent))
            .map(|t| t.order_index + 1)
            .max()
            .unwrap_or(0);
        let todo = Todo {
            id: 0,
            order_index,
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

    /// Changes one field of a todo and saves it; returns the old value
    ///
    /// Every single-field change goes through here (editing now, Lua later),
    /// so "todo field changed" events can hook in at one place.
    pub fn set_todo_field(&mut self, id: Id, value: TodoField) -> Result<TodoField> {
        let Some(todo) = self.todos.get(&id) else {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        };
        let old = value.read(todo);
        let sql = format!("UPDATE todo SET {} = ?1 WHERE id = ?2", value.column());
        match &value {
            TodoField::Description(v) => self.conn.execute(&sql, params![v, id]),
            TodoField::Due(v) => self.conn.execute(&sql, params![v.map(encode_datetime), id]),
            TodoField::Effort(v) | TodoField::Urgency(v) => self.conn.execute(&sql, params![v, id]),
            TodoField::Recurrence(v) => {
                self.conn.execute(&sql, params![v.map(encode_interval), id])
            }
            TodoField::Pending(v) => self.conn.execute(&sql, params![v, id]),
        }?;
        if let Some(todo) = self.todos.get_mut(&id) {
            value.write(todo);
        }
        Ok(old)
    }

    /// Renames a workspace and saves it; returns the old description
    pub fn set_workspace_description(&mut self, id: Id, description: &str) -> Result<String> {
        let Some(workspace) = self.workspaces.get(&id) else {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        };
        let old = workspace.description.clone();
        self.conn.execute(
            "UPDATE workspace SET description = ?1 WHERE id = ?2",
            params![description, id],
        )?;
        if let Some(workspace) = self.workspaces.get_mut(&id) {
            workspace.description = description.to_string();
        }
        Ok(old)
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

/// One field of a todo with a value, for single-field changes
#[derive(Clone, Debug, PartialEq)]
pub enum TodoField {
    Description(String),
    Due(Option<NaiveDateTime>),
    Effort(i64),
    Recurrence(Option<TimeDelta>),
    Urgency(i64),
    Pending(bool),
}

impl TodoField {
    /// The field's name, which is also its database column
    pub fn column(&self) -> &'static str {
        match self {
            TodoField::Description(_) => "description",
            TodoField::Due(_) => "due",
            TodoField::Effort(_) => "effort",
            TodoField::Recurrence(_) => "recurrence",
            TodoField::Urgency(_) => "urgency",
            TodoField::Pending(_) => "pending",
        }
    }

    /// The same field's current value in `todo`
    pub fn read(&self, todo: &Todo) -> TodoField {
        match self {
            TodoField::Description(_) => TodoField::Description(todo.description.clone()),
            TodoField::Due(_) => TodoField::Due(todo.due),
            TodoField::Effort(_) => TodoField::Effort(todo.effort),
            TodoField::Recurrence(_) => TodoField::Recurrence(todo.recurrence),
            TodoField::Urgency(_) => TodoField::Urgency(todo.urgency),
            TodoField::Pending(_) => TodoField::Pending(todo.pending),
        }
    }

    fn write(&self, todo: &mut Todo) {
        match self {
            TodoField::Description(v) => todo.description = v.clone(),
            TodoField::Due(v) => todo.due = *v,
            TodoField::Effort(v) => todo.effort = *v,
            TodoField::Recurrence(v) => todo.recurrence = *v,
            TodoField::Urgency(v) => todo.urgency = *v,
            TodoField::Pending(v) => todo.pending = *v,
        }
    }
}

/// One item in either tree
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Workspace(Id),
    Todo(Id),
}

impl Node {
    pub fn id(self) -> Id {
        match self {
            Node::Workspace(id) | Node::Todo(id) => id,
        }
    }

    /// The item `id` of the same kind
    pub fn like(self, id: Id) -> Node {
        match self {
            Node::Workspace(_) => Node::Workspace(id),
            Node::Todo(_) => Node::Todo(id),
        }
    }

    /// Its table in the database
    fn table(self) -> &'static str {
        match self {
            Node::Workspace(_) => "workspace",
            Node::Todo(_) => "todo",
        }
    }
}

/// Ids by `(order_index, id)`
fn ordered(items: impl Iterator<Item = (i64, Id)>) -> Vec<Id> {
    let mut items: Vec<_> = items.collect();
    items.sort();
    items.into_iter().map(|(_, id)| id).collect()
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

        assert_eq!(store.children(Node::Workspace(store.root())), vec![a, b]);
        assert_eq!(store.children(Node::Workspace(a)), vec![child]);
        assert_eq!(
            store.parent(Node::Workspace(child)),
            Some(Node::Workspace(a))
        );
        assert_eq!(store.parent(Node::Workspace(a)), None);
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
        let w = store.children(Node::Workspace(store.root()))[0];
        let t = store.workspace_todos(w)[0];
        let todo = store.todo(t).unwrap();
        assert_eq!(todo.description, "Ship");
        assert_eq!(todo.recurrence, Some(TimeDelta::days(7)));
        assert_eq!(todo.due, decode_datetime("2025-01-31 14:30:00"));
    }

    #[test]
    fn single_field_changes_are_saved_and_return_the_old_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dooit.db");
        let due = decode_datetime("2027-01-31 17:00:00");
        let (w, t) = {
            let mut store = Store::open(&path).unwrap();
            let w = store.add_workspace(None, "Work").unwrap();
            let t = store.add_todo(TodoParent::Workspace(w), "Ship").unwrap();

            let old = store
                .set_todo_field(t, TodoField::Description("Ship it".into()))
                .unwrap();
            assert_eq!(old, TodoField::Description("Ship".into()));
            store.set_todo_field(t, TodoField::Due(due)).unwrap();
            store.set_todo_field(t, TodoField::Effort(3)).unwrap();
            let old = store
                .set_todo_field(t, TodoField::Recurrence(Some(TimeDelta::weeks(2))))
                .unwrap();
            assert_eq!(old, TodoField::Recurrence(None));
            store.set_todo_field(t, TodoField::Urgency(4)).unwrap();
            store.set_todo_field(t, TodoField::Pending(false)).unwrap();
            let old = store.set_workspace_description(w, "Job").unwrap();
            assert_eq!(old, "Work");
            assert_eq!(store.todo(t).unwrap().effort, 3);
            (w, t)
        };

        let store = Store::open(&path).unwrap();
        let todo = store.todo(t).unwrap();
        assert_eq!(todo.description, "Ship it");
        assert_eq!(todo.due, due);
        assert_eq!(todo.effort, 3);
        assert_eq!(todo.recurrence, Some(TimeDelta::weeks(2)));
        assert_eq!(todo.urgency, 4);
        assert!(!todo.pending);
        assert_eq!(store.workspace(w).unwrap().description, "Job");

        let raw: (String, String) = store
            .conn()
            .query_row("SELECT due, recurrence FROM todo WHERE id = ?1", [t], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(
            raw,
            (
                "2027-01-31 17:00:00.000000".into(),
                "1970-01-15 00:00:00.000000".into()
            )
        );
    }

    #[test]
    fn changing_a_missing_todo_is_an_error() {
        let mut store = Store::open_in_memory().unwrap();
        assert!(store.set_todo_field(42, TodoField::Effort(1)).is_err());
        assert!(store.set_workspace_description(42, "x").is_err());
    }

    #[test]
    fn only_other_connections_count_as_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dooit.db");
        let mut store = Store::open(&path).unwrap();
        let w = store.add_workspace(None, "Mine").unwrap();
        store.add_todo(TodoParent::Workspace(w), "mine").unwrap();
        assert!(!store.changed_elsewhere().unwrap());

        let other = Connection::open(&path).unwrap();
        other
            .execute("UPDATE workspace SET description = 'Theirs'", [])
            .unwrap();
        assert!(store.changed_elsewhere().unwrap());
        store.reload().unwrap();
        assert!(!store.changed_elsewhere().unwrap());
        assert_eq!(store.workspace(w).unwrap().description, "Theirs");

        store.set_workspace_description(w, "Mine again").unwrap();
        assert!(!store.changed_elsewhere().unwrap());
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
        assert_eq!(store.children(Node::Workspace(store.root())).len(), 1);
    }
}
