//! Changes another program makes to the database show up (decision G)

mod common;

use common::{app, press, render, text};
use dooit::app::{App, Focus, Mode};
use dooit::notify::Level;
use dooit::store::{Id, Store, TodoParent};
use rusqlite::Connection;
use tempfile::TempDir;

/// dooit on a database file, and another connection to the same file
struct Setup {
    app: App,
    other: Connection,
    alpha: Id,
    beta: Id,
    _dir: TempDir,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    let mut store = Store::open(&path).unwrap();
    let alpha = store.add_workspace(None, "Alpha").unwrap();
    let beta = store.add_workspace(None, "Beta").unwrap();
    for name in ["one", "two", "three"] {
        store.add_todo(TodoParent::Workspace(alpha), name).unwrap();
    }
    Setup {
        app: app(store),
        other: Connection::open(&path).unwrap(),
        alpha,
        beta,
        _dir: dir,
    }
}

fn todo_named(app: &App, name: &str) -> Id {
    app.store
        .todos()
        .find(|t| t.description == name)
        .unwrap_or_else(|| panic!("no todo {name:?}"))
        .id
}

fn cursor_text(app: &App) -> Option<String> {
    app.current_todo()
        .map(|id| app.store.todo(id).unwrap().description.clone())
}

#[test]
fn outside_changes_show_up() {
    let mut s = setup();
    press(&mut s.app, &["j"]);
    assert!(!s.app.reload_if_changed());

    s.other
        .execute(
            "UPDATE workspace SET description = 'Renamed' WHERE id = ?1",
            [s.alpha],
        )
        .unwrap();
    assert!(s.app.reload_if_changed());
    assert!(text(&render(&mut s.app, 100, 10)).contains("Renamed"));
    // only once
    assert!(!s.app.reload_if_changed());
}

#[test]
fn dooits_own_writes_dont_trigger_a_reload() {
    let mut s = setup();
    press(&mut s.app, &["j", "tab", "a"]);
    s.app.handle_paste("four");
    press(
        &mut s.app,
        &["enter", "c", "=", "K", "Y", "p", "x", "x", "y"],
    );
    press(&mut s.app, &["tab", "i", "x", "enter"]);
    assert!(!s.app.reload_if_changed());
}

#[test]
fn cursors_stay_on_their_items() {
    let mut s = setup();
    // Alpha's "two"
    press(&mut s.app, &["j", "tab", "j", "j"]);
    assert_eq!(cursor_text(&s.app).as_deref(), Some("two"));

    // another program adds a todo above it and a workspace above Alpha
    s.other
        .execute_batch(&format!(
            "UPDATE todo SET order_index = order_index + 1 WHERE parent_workspace_id = {a};
             INSERT INTO todo (order_index, description, effort, urgency, pending, parent_workspace_id)
             VALUES (0, 'zero', 0, 1, 1, {a});
             UPDATE workspace SET order_index = order_index + 1 WHERE is_root = 0;
             INSERT INTO workspace (order_index, description, is_root, parent_workspace_id)
             VALUES (0, 'First', 0, (SELECT id FROM workspace WHERE is_root = 1));",
            a = s.alpha
        ))
        .unwrap();
    assert!(s.app.reload_if_changed());

    assert_eq!(s.app.current_workspace(), Some(s.alpha));
    assert_eq!(cursor_text(&s.app).as_deref(), Some("two"));
    assert_eq!(s.app.focus, Focus::Todos);
    let screen = text(&render(&mut s.app, 100, 10));
    assert!(
        screen.contains("zero") && screen.contains("First"),
        "{screen}"
    );
}

#[test]
fn a_cursor_on_a_removed_item_keeps_its_row() {
    let mut s = setup();
    press(&mut s.app, &["j", "tab", "j", "j"]);
    let two = todo_named(&s.app, "two");
    s.other
        .execute("DELETE FROM todo WHERE id = ?1", [two])
        .unwrap();
    assert!(s.app.reload_if_changed());
    // like Python's refresh: the same row, now "three"
    assert_eq!(cursor_text(&s.app).as_deref(), Some("three"));
}

#[test]
fn removing_the_focused_workspace_moves_focus_back() {
    let mut s = setup();
    press(&mut s.app, &["j", "tab", "j"]);
    s.other
        .execute_batch(&format!(
            "DELETE FROM todo WHERE parent_workspace_id = {a};
             DELETE FROM workspace WHERE id = {a};",
            a = s.alpha
        ))
        .unwrap();
    assert!(s.app.reload_if_changed());
    // the same row is now Beta, whose (empty) todos keep the focus, as when
    // dooit itself removes a workspace
    assert_eq!(s.app.current_workspace(), Some(s.beta));
    assert_eq!(s.app.focus, Focus::Todos);
    assert!(!s.app.todo_trees.contains_key(&s.alpha));

    s.other
        .execute("DELETE FROM workspace WHERE id = ?1", [s.beta])
        .unwrap();
    assert!(s.app.reload_if_changed());
    assert_eq!(s.app.current_workspace(), None);
    assert_eq!(s.app.focus, Focus::Workspaces);
    assert!(text(&render(&mut s.app, 100, 10)).contains("Welcome to Dooit!"));
}

#[test]
fn expand_state_and_filters_survive() {
    let mut s = setup();
    let one = todo_named(&s.app, "one");
    s.app
        .store
        .add_todo(TodoParent::Todo(one), "child")
        .unwrap();
    press(&mut s.app, &["j", "tab", "j", "z", "/", "o", "enter"]);
    let before = text(&render(&mut s.app, 100, 10));
    assert!(before.contains("child"));

    s.other
        .execute(
            "UPDATE todo SET description = 'three!' WHERE description = 'three'",
            [],
        )
        .unwrap();
    assert!(s.app.reload_if_changed());
    let state = s.app.todo_trees[&s.alpha].clone();
    assert_eq!(state.filter, "o");
    let after = text(&render(&mut s.app, 100, 10));
    assert!(
        after.contains("child") && after.contains("three!"),
        "{after}"
    );
}

#[test]
fn an_edit_in_progress_keeps_its_text() {
    let mut s = setup();
    press(&mut s.app, &["j", "tab", "j", "i"]);
    s.app.handle_paste(" and more");
    s.other
        .execute("UPDATE todo SET urgency = 3 WHERE description = 'two'", [])
        .unwrap();
    assert!(s.app.reload_if_changed());

    assert_eq!(s.app.mode, Mode::Insert);
    press(&mut s.app, &["enter"]);
    let one = s
        .app
        .store
        .todo(todo_named(&s.app, "one and more"))
        .unwrap();
    assert_eq!(one.urgency, 1);
    assert_eq!(
        s.app.store.todo(todo_named(&s.app, "two")).unwrap().urgency,
        3
    );
}

#[test]
fn an_edit_of_a_removed_item_ends_with_a_warning() {
    let mut s = setup();
    press(&mut s.app, &["j", "tab", "j", "i"]);
    let one = todo_named(&s.app, "one");
    s.other
        .execute("DELETE FROM todo WHERE id = ?1", [one])
        .unwrap();
    assert!(s.app.reload_if_changed());

    assert_eq!(s.app.mode, Mode::Normal);
    assert!(s.app.editing.is_none());
    match &s.app.overlay {
        Some(dooit::app::BarOverlay::Notification(n)) => assert_eq!(n.level, Level::Warning),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_database_file_replaced_by_another_one_is_picked_up() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    let mut store = Store::open(&path).unwrap();
    store.add_workspace(None, "Old").unwrap();
    let mut app = app(store);
    // dooit's own writes still don't count
    press(&mut app, &["j", "a"]);
    app.handle_paste("Mine");
    press(&mut app, &["enter"]);
    assert!(!app.reload_if_changed());

    // a sync tool writes a new copy beside it and renames it over the file
    let incoming = dir.path().join("dooit.db.incoming");
    let mut other = Store::open(&incoming).unwrap();
    other.add_workspace(None, "Synced").unwrap();
    drop(other);
    std::fs::rename(&incoming, &path).unwrap();

    assert!(app.reload_if_changed());
    let names: Vec<&str> = app
        .store
        .workspaces()
        .map(|w| w.description.as_str())
        .collect();
    assert_eq!(names, ["Synced"]);
    assert!(text(&render(&mut app, 100, 10)).contains("Synced"));
    // only once
    assert!(!app.reload_if_changed());

    // and dooit now writes to the new file
    press(&mut app, &["j", "a"]);
    app.handle_paste("After");
    press(&mut app, &["enter"]);
    assert!(!app.reload_if_changed());
    let reopened = Store::open(&path).unwrap();
    let mut names: Vec<&str> = reopened
        .workspaces()
        .map(|w| w.description.as_str())
        .collect();
    names.sort();
    assert_eq!(names, ["After", "Synced"]);
}

#[test]
fn a_database_file_copied_over_in_place_is_picked_up() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    let mut store = Store::open(&path).unwrap();
    store.add_workspace(None, "Old").unwrap();
    let mut app = app(store);

    // `cp new dooit.db`: same file, new bytes
    let incoming = dir.path().join("new.db");
    let mut other = Store::open(&incoming).unwrap();
    other.add_workspace(None, "Copied").unwrap();
    other.add_workspace(None, "Over").unwrap();
    drop(other);
    std::fs::copy(&incoming, &path).unwrap();

    assert!(app.reload_if_changed());
    let mut names: Vec<&str> = app
        .store
        .workspaces()
        .map(|w| w.description.as_str())
        .collect();
    names.sort();
    assert_eq!(names, ["Copied", "Over"]);
}
