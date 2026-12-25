mod common;

use common::{app, press, render, text};
use dooit::app::{App, BarOverlay, Focus, Mode};
use dooit::notify::Level;
use dooit::store::{Id, Store, TodoField, TodoParent};
use dooit::theme::Theme;
use dooit::tree::Node;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

/// Workspaces Alpha, Beta, Gamma, each with todos "<name> 0" and "<name> 1"
fn sample() -> (Store, [Id; 3]) {
    let mut store = Store::open_in_memory().unwrap();
    let ids = ["Alpha", "Beta", "Gamma"].map(|name| {
        let ws = store.add_workspace(None, name).unwrap();
        for i in 0..2 {
            store
                .add_todo(TodoParent::Workspace(ws), &format!("{name} {i}"))
                .unwrap();
        }
        ws
    });
    (store, ids)
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&c.to_string());
    }
}

fn notification(app: &App) -> Option<(Level, String)> {
    let Some(BarOverlay::Notification(n)) = &app.overlay else {
        return None;
    };
    let message = n.message.spans.iter().map(|s| s.content.as_ref()).collect();
    Some((n.level, message))
}

fn workspace_names(app: &App) -> Vec<String> {
    app.workspace_rows()
        .iter()
        .map(|r| {
            app.store
                .workspace(r.node.id())
                .unwrap()
                .description
                .clone()
        })
        .collect()
}

/// Visible todo rows as "  " per depth plus the description
fn todo_lines(app: &App) -> Vec<String> {
    app.todo_rows()
        .iter()
        .map(|r| {
            let todo = app.store.todo(r.node.id()).unwrap();
            format!("{}{}", "  ".repeat(r.depth), todo.description)
        })
        .collect()
}

fn cursor_name(app: &App) -> Option<String> {
    match app.focused_node()? {
        Node::Workspace(id) => Some(app.store.workspace(id)?.description.clone()),
        Node::Todo(id) => Some(app.store.todo(id)?.description.clone()),
    }
}

fn bar_line(buffer: &Buffer) -> String {
    text(buffer).lines().last().unwrap().to_string()
}

#[test]
fn a_adds_the_first_workspace_of_an_empty_tree_and_edits_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    let mut app = app(Store::open(&path).unwrap());
    press(&mut app, &["a"]);
    assert_eq!(app.mode, Mode::Insert);
    type_text(&mut app, "Home");
    press(&mut app, &["enter"]);
    assert_eq!(workspace_names(&app), ["Home"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Home"));

    let store = Store::open(&path).unwrap();
    let ws = store.children(Node::Workspace(store.root()));
    assert_eq!(store.workspace(ws[0]).unwrap().description, "Home");
}

#[test]
fn a_adds_a_sibling_right_below_and_an_empty_one_is_kept() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "a"]);
    assert_eq!(app.mode, Mode::Insert);
    press(&mut app, &["escape"]);
    assert_eq!(workspace_names(&app), ["Alpha", "", "Beta", "Gamma"]);
    assert_eq!(cursor_name(&app).as_deref(), Some(""));

    press(&mut app, &["tab"]);
    assert_eq!(app.focus, Focus::Todos);
    // a new workspace has no todos: `a` adds the first one
    press(&mut app, &["a"]);
    type_text(&mut app, "first");
    press(&mut app, &["enter", "a"]);
    type_text(&mut app, "second");
    press(&mut app, &["enter", "k", "a"]);
    type_text(&mut app, "between");
    press(&mut app, &["enter"]);
    assert_eq!(todo_lines(&app), ["first", "between", "second"]);
}

#[test]
fn a_with_no_highlighted_item_is_an_error() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "a"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No item selected".into()))
    );
    assert_eq!(todo_lines(&app), ["Alpha 0", "Alpha 1"]);
}

#[test]
fn capital_a_adds_a_last_child_and_expands_the_parent() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "A"]);
    type_text(&mut app, "child");
    press(&mut app, &["enter", "k", "A"]);
    type_text(&mut app, "second child");
    press(&mut app, &["enter"]);
    assert_eq!(
        todo_lines(&app),
        ["Alpha 0", "  child", "  second child", "Alpha 1"]
    );
    assert_eq!(cursor_name(&app).as_deref(), Some("second child"));

    // workspaces too
    press(&mut app, &["tab", "A", "escape"]);
    assert_eq!(workspace_names(&app), ["Alpha", "", "Beta", "Gamma"]);
    let rows = app.workspace_rows();
    assert_eq!(rows[1].depth, 1);
}

#[test]
fn a_new_child_of_a_completed_todo_reopens_it() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "c"]);
    let parent = app.current_todo().unwrap();
    assert!(!app.store.todo(parent).unwrap().pending);
    press(&mut app, &["A", "escape"]);
    assert!(app.store.todo(parent).unwrap().pending);
}

/// The bar's text while asking before removing the item under the cursor
fn prompt(app: &mut App, width: u16) -> String {
    press(app, &["x", "x"]);
    let screen = text(&render(app, width, 10));
    press(app, &["n"]);
    screen.lines().last().unwrap().trim().to_string()
}

#[test]
fn the_remove_prompt_names_the_item_and_counts_what_is_inside() {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    store.add_workspace(Some(work), "Reports").unwrap();
    let deep = store.add_workspace(Some(work), "Deep").unwrap();
    store.add_workspace(None, "Empty").unwrap();
    store
        .add_todo(TodoParent::Workspace(work), "Buy milk")
        .unwrap();
    let trip = store
        .add_todo(TodoParent::Workspace(work), "Plan trip")
        .unwrap();
    let flights = store
        .add_todo(TodoParent::Todo(trip), "Book flights")
        .unwrap();
    store
        .add_todo(TodoParent::Todo(flights), "Pick seats")
        .unwrap();
    store.add_todo(TodoParent::Todo(trip), "Pack").unwrap();
    store.add_todo(TodoParent::Workspace(deep), "Read").unwrap();
    let mut app = app(store);

    press(&mut app, &["j"]);
    assert_eq!(
        prompt(&mut app, 100),
        r#"Remove "Work" and its 2 workspaces and 6 todos? [y/N]"#
    );
    press(&mut app, &["G"]);
    assert_eq!(prompt(&mut app, 100), r#"Remove "Empty"? [y/N]"#);
    press(&mut app, &["g", "g", "tab", "j"]);
    assert_eq!(prompt(&mut app, 100), r#"Remove "Buy milk"? [y/N]"#);
    press(&mut app, &["j"]);
    assert_eq!(
        prompt(&mut app, 100),
        r#"Remove "Plan trip" and its 3 todos? [y/N]"#
    );
    // a long description is cut short to fit the bar
    assert_eq!(
        prompt(&mut app, 39),
        r#"Remove "Plan…" and its 3 todos? [y/N]"#
    );
    press(&mut app, &["z", "j"]);
    assert_eq!(
        prompt(&mut app, 100),
        r#"Remove "Book flights" and its 1 todo? [y/N]"#
    );
}

#[test]
fn xx_asks_before_removing() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "j", "x", "x"]);
    assert_eq!(app.mode, Mode::Confirm);

    let buffer = render(&mut app, 100, 10);
    insta::assert_snapshot!(text(&buffer));
    let theme = Theme::nord();
    assert_eq!(buffer[(0, 9)].bg, theme.red);
    assert!(!buffer[(0, 9)].modifier.contains(Modifier::BOLD));
    let first = &buffer[(1, 9)];
    assert_eq!(first.symbol(), "R");
    assert_eq!((first.fg, first.bg), (theme.background1, theme.red));
    assert!(first.modifier.contains(Modifier::BOLD));
    assert_eq!(buffer[(99, 9)].bg, theme.red);

    // any key but y keeps the items, and runs no action
    press(&mut app, &["j"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        notification(&app),
        Some((Level::Info, "The items were retained".into()))
    );
    assert_eq!(workspace_names(&app), ["Alpha", "Beta", "Gamma"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Beta"));

    press(&mut app, &["x", "x", "y"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "The items were deleted".into()))
    );
    assert_eq!(workspace_names(&app), ["Alpha", "Gamma"]);
    let buffer = render(&mut app, 100, 10);
    assert!(bar_line(&buffer).starts_with(" The items were deleted "));

    // capital Y confirms too, like Python's `key.lower()`
    press(&mut app, &["x", "x", "Y"]);
    assert_eq!(workspace_names(&app), ["Alpha"]);
}

#[test]
fn removing_a_workspace_shows_the_next_one_then_the_dashboard() {
    let (store, [alpha, beta, gamma]) = sample();
    let mut app = app(store);
    app.settings.confirm_delete = false;
    let sub = app.store.add_workspace(Some(beta), "Sub").unwrap();
    app.store
        .add_todo(TodoParent::Workspace(sub), "sub todo")
        .unwrap();

    // expand Beta and visit its todos so it has state to drop
    press(&mut app, &["j", "j", "z", "tab", "j", "tab", "k"]);
    assert_eq!(workspace_names(&app), ["Alpha", "Beta", "Sub", "Gamma"]);
    press(&mut app, &["j", "x", "x"]);
    assert_eq!(notification(&app), None);
    assert_eq!(workspace_names(&app), ["Alpha", "Gamma"]);
    assert_eq!(app.current_workspace(), Some(gamma));
    assert_eq!(todo_lines(&app), ["Gamma 0", "Gamma 1"]);
    assert!(!app.todo_trees.contains_key(&beta));
    assert!(!app.expanded.is_expanded(Node::Workspace(beta)));
    assert_eq!(app.store.todos().count(), 4);

    // removing the last row moves up
    press(&mut app, &["x", "x"]);
    assert_eq!(app.current_workspace(), Some(alpha));
    press(&mut app, &["x", "x"]);
    assert_eq!(app.current_workspace(), None);
    assert_eq!(app.store.todos().count(), 0);
    let screen = text(&render(&mut app, 100, 10));
    assert!(screen.contains("Welcome to Dooit!"), "{screen}");
    assert!(screen.contains("No items to disp"), "{screen}");
}

#[test]
fn removing_a_todo_keeps_the_cursor_on_the_same_row() {
    let (store, _) = sample();
    let mut app = app(store);
    app.settings.confirm_delete = false;
    press(&mut app, &["j", "tab", "j", "A", "escape", "k", "x", "x"]);
    // the parent and its child went; the cursor is on what was below
    assert_eq!(todo_lines(&app), ["Alpha 1"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Alpha 1"));
    press(&mut app, &["x", "x"]);
    assert!(todo_lines(&app).is_empty());
    assert_eq!(app.current_todo(), None);
    press(&mut app, &["x", "x"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No item selected".into()))
    );
}

#[test]
fn shifting_moves_the_item_among_its_siblings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    let mut store = Store::open(&path).unwrap();
    let ws = store.add_workspace(None, "w").unwrap();
    for name in ["a", "b", "c"] {
        store.add_todo(TodoParent::Workspace(ws), name).unwrap();
    }
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "J", "J", "J"]);
    assert_eq!(todo_lines(&app), ["b", "c", "a"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("a"));
    press(&mut app, &["K"]);
    assert_eq!(todo_lines(&app), ["b", "a", "c"]);

    let store = Store::open(&path).unwrap();
    let order: Vec<String> = store
        .workspace_todos(ws)
        .into_iter()
        .map(|id| store.todo(id).unwrap().description.clone())
        .collect();
    assert_eq!(order, ["b", "a", "c"]);

    // workspaces shift too
    let (store, _) = sample();
    let mut app = common::app(store);
    press(&mut app, &["j", "J"]);
    assert_eq!(workspace_names(&app), ["Beta", "Alpha", "Gamma"]);
}

#[test]
fn z_toggles_expansion_and_capital_z_jumps_to_the_parent() {
    let (mut store, [alpha, ..]) = sample();
    let first = store.workspace_todos(alpha)[0];
    let child = store.add_todo(TodoParent::Todo(first), "child").unwrap();
    store
        .add_todo(TodoParent::Todo(child), "grandchild")
        .unwrap();
    let mut app = app(store);

    press(&mut app, &["j", "tab", "j", "z"]);
    assert_eq!(todo_lines(&app), ["Alpha 0", "  child", "Alpha 1"]);
    press(&mut app, &["j", "z", "j"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("grandchild"));
    press(&mut app, &["Z"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("child"));
    assert_eq!(todo_lines(&app), ["Alpha 0", "  child", "Alpha 1"]);
    press(&mut app, &["Z"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Alpha 0"));
    assert_eq!(todo_lines(&app), ["Alpha 0", "Alpha 1"]);
    // a top-level item has no parent to toggle
    press(&mut app, &["Z"]);
    assert_eq!(todo_lines(&app), ["Alpha 0", "Alpha 1"]);

    // expand state is kept per item for the session: child stays collapsed
    press(&mut app, &["z"]);
    assert_eq!(todo_lines(&app), ["Alpha 0", "  child", "Alpha 1"]);
    press(&mut app, &["j", "z", "tab", "j", "k"]);
    assert_eq!(
        todo_lines(&app),
        ["Alpha 0", "  child", "    grandchild", "Alpha 1"]
    );

    // workspaces: a top-level one has the invisible root above it
    press(&mut app, &["A", "escape", "Z"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Alpha"));
    assert_eq!(workspace_names(&app), ["Alpha", "Beta", "Gamma"]);
    press(&mut app, &["Z"]);
    assert_eq!(workspace_names(&app), ["Alpha", "Beta", "Gamma"]);
}

#[test]
fn c_toggles_completion_with_propagation() {
    let (mut store, [alpha, ..]) = sample();
    let first = store.workspace_todos(alpha)[0];
    let child = store.add_todo(TodoParent::Todo(first), "child").unwrap();
    let grandchild = store.add_todo(TodoParent::Todo(child), "gc").unwrap();
    let mut app = app(store);
    app.settings.expand_todos = true;
    let pending = |app: &App, id| app.store.todo(id).unwrap().pending;

    // in the workspace pane, c does nothing
    press(&mut app, &["j", "c"]);
    assert_eq!(notification(&app), None);

    press(&mut app, &["tab", "c"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No item selected".into()))
    );

    press(&mut app, &["j", "c"]);
    assert!(!pending(&app, first) && !pending(&app, child) && !pending(&app, grandchild));
    press(&mut app, &["j", "j", "c"]);
    assert!(pending(&app, first) && pending(&app, child) && pending(&app, grandchild));
    press(&mut app, &["c"]);
    assert!(!pending(&app, first) && !pending(&app, child));

    // the status shows in the pane
    let screen = text(&render(&mut app, 100, 10));
    assert!(screen.contains("x  Alpha 0"), "{screen}");
    assert!(screen.contains("o  Alpha 1"), "{screen}");
}

#[test]
fn editing_the_status_propagates_too() {
    let (mut store, [alpha, ..]) = sample();
    let first = store.workspace_todos(alpha)[0];
    let child = store.add_todo(TodoParent::Todo(first), "child").unwrap();
    let mut app = app(store);
    app.set_todo_field(first, TodoField::Pending(false))
        .unwrap();
    assert!(!app.store.todo(child).unwrap().pending);

    press(&mut app, &["j", "tab", "j", "z", "j"]);
    app.run_action("edit", &["status".into()]).unwrap();
    press(&mut app, &["ctrl+l", "o", "enter"]);
    assert!(app.store.todo(child).unwrap().pending);
    assert!(app.store.todo(first).unwrap().pending);
}

#[test]
fn urgency_goes_up_and_down_within_one_to_four() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j"]);
    let id = app.current_todo().unwrap();
    let urgency = |app: &App| app.store.todo(id).unwrap().urgency;

    press(&mut app, &["=", "+", "=", "+"]);
    assert_eq!(urgency(&app), 4);
    press(&mut app, &["-"]);
    assert_eq!(urgency(&app), 3);
    press(&mut app, &["_", "_", "_"]);
    assert_eq!(urgency(&app), 1);

    // not for workspaces
    press(&mut app, &["tab", "="]);
    assert_eq!(urgency(&app), 1);
    assert_eq!(notification(&app), None);
}
