mod common;

use chrono::NaiveDate;
use common::{app, press, render, render_cursor, text};
use dooit::app::{App, BarOverlay, Focus, Mode};
use dooit::notify::Level;
use dooit::store::{Id, Store, TodoField, TodoParent};
use dooit::theme::{Theme, blend};
use dooit::tree::Node;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};

/// Alpha (with a sub-workspace "Sub") and Beta; Alpha's todos are "Buy milk",
/// "buy Bread" and "Call mom", which has an overdue child "milk the cow"
/// (the scene used to compare against Python)
fn sample() -> (Store, [Id; 2]) {
    let mut store = Store::open_in_memory().unwrap();
    let alpha = store.add_workspace(None, "Alpha").unwrap();
    store.add_workspace(Some(alpha), "Sub").unwrap();
    let beta = store.add_workspace(None, "Beta").unwrap();
    let mut last = 0;
    for name in ["Buy milk", "buy Bread", "Call mom"] {
        last = store.add_todo(TodoParent::Workspace(alpha), name).unwrap();
    }
    let child = store
        .add_todo(TodoParent::Todo(last), "milk the cow")
        .unwrap();
    let due = NaiveDate::from_ymd_opt(2020, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    store
        .set_todo_field(child, TodoField::Due(Some(due)))
        .unwrap();
    (store, [alpha, beta])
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

/// Visible rows of the focused tree as "  " per depth plus the description,
/// in brackets when dimmed
fn lines(app: &App) -> Vec<String> {
    let rows = match app.focus {
        Focus::Workspaces => app.workspace_rows(),
        Focus::Todos => app.todo_rows(),
    };
    rows.iter()
        .map(|r| {
            let name = app.store.description(r.node);
            let name = if r.dimmed {
                format!("[{name}]")
            } else {
                name.to_string()
            };
            format!("{}{}", "  ".repeat(r.depth), name)
        })
        .collect()
}

fn todo_lines(app: &App) -> Vec<String> {
    app.todo_rows()
        .iter()
        .map(|r| format!("{}{}", "  ".repeat(r.depth), app.store.description(r.node)))
        .collect()
}

fn cursor_name(app: &App) -> Option<String> {
    app.focused_node()
        .map(|n| app.store.description(n).to_string())
}

fn bar_line(buffer: &Buffer) -> String {
    text(buffer).lines().last().unwrap().trim_end().to_string()
}

/// Foreground of the first cell on row `y` whose symbol is `symbol`, from `x`
fn fg_of(buffer: &Buffer, y: u16, from: u16, symbol: &str) -> Color {
    (from..buffer.area.width)
        .map(|x| &buffer[(x, y)])
        .find(|c| c.symbol() == symbol)
        .unwrap_or_else(|| panic!("no {symbol:?} on row {y}"))
        .fg
}

#[test]
fn search_dims_rows_that_dont_match_and_expands_everything() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "/", "m"]);
    assert_eq!(app.mode, Mode::Search);
    assert_eq!(
        lines(&app),
        ["Buy milk", "[buy Bread]", "Call mom", "  milk the cow"]
    );

    let (buffer, cursor) = render_cursor(&mut app, 100, 10);
    insta::assert_snapshot!(text(&buffer));

    let theme = Theme::nord();
    let dimmed = blend(theme.foreground1, theme.background1, 0.5);
    assert_eq!(dimmed, Color::Rgb(0x83, 0x89, 0x94));
    let row = 3;
    assert_eq!(fg_of(&buffer, row, 20, "b"), dimmed);
    assert_eq!(buffer[(23, row)].bg, theme.background1);
    // its own colours stay: the status icon and the urgency
    assert_eq!(fg_of(&buffer, row, 20, "o"), theme.yellow);
    assert_eq!(fg_of(&buffer, row, 20, "!"), theme.green);
    // the placeholder is dim on top of that
    assert_eq!(
        fg_of(&buffer, row, 30, "-"),
        blend(dimmed, theme.background1, 0.5)
    );
    // a matching row keeps the normal colours
    assert_eq!(fg_of(&buffer, 4, 20, "C"), theme.foreground3);

    // the matching text stands out, in yellow and bold
    let (m, u) = (&buffer[(30, 2)], &buffer[(27, 2)]);
    assert_eq!((m.symbol(), m.fg), ("m", theme.yellow));
    assert!(m.modifier.contains(Modifier::BOLD));
    assert_eq!((u.symbol(), u.fg), ("u", theme.foreground3));
    let mom: Vec<_> = (20..40)
        .map(|x| &buffer[(x, 4)])
        .filter(|c| c.symbol() == "m")
        .collect();
    assert!(mom.len() == 2 && mom.iter().all(|c| c.fg == theme.yellow));

    // the search bar: the mode's label, the query with the terminal cursor
    // after it, and how many match, on background2
    assert_eq!(
        bar_line(&buffer),
        format!(" SEARCH  m{}3 matches", " ".repeat(80))
    );
    assert_eq!(cursor, Some((10, 9)));
    assert_eq!(
        (buffer[(1, 9)].fg, buffer[(1, 9)].bg),
        (theme.background1, theme.primary)
    );
    for x in [9, 50, 98, 99] {
        let cell = &buffer[(x, 9)];
        assert_eq!((cell.fg, cell.bg), (theme.foreground3, theme.background2));
    }
    // still highlighted once the search is kept
    press(&mut app, &["enter"]);
    assert_eq!(render(&mut app, 100, 10)[(30, 2)].fg, theme.yellow);
}

#[test]
fn the_search_bar_counts_the_matches() {
    let (store, _) = sample();
    let mut app = app(store);
    let count = |app: &mut App| {
        let bar = bar_line(&render(app, 60, 10));
        bar.rsplit("  ").next().unwrap().to_string()
    };
    press(&mut app, &["j", "tab", "j", "/", "C"]);
    assert_eq!(count(&mut app), "1 match");
    press(&mut app, &["z"]);
    assert_eq!(count(&mut app), "no matches");
    // nothing typed yet, nothing counted
    press(&mut app, &["ctrl+l"]);
    assert_eq!(bar_line(&render(&mut app, 60, 10)), " SEARCH");
}

#[test]
fn the_cursor_leaves_a_row_that_stops_matching() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "/", "C"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Call mom"));

    // the next match below, else round from the top
    press(&mut app, &["escape", "G", "/", "B"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Buy milk"));
}

#[test]
fn a_highlighted_row_that_doesnt_match_is_drawn_dimmed() {
    let (store, _) = sample();
    let mut app = app(store);
    // nothing matches, so the cursor stays where it was
    press(&mut app, &["j", "tab", "j", "/", "z"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Buy milk"));
    let buffer = render(&mut app, 100, 10);
    let theme = Theme::nord();
    let dimmed = blend(theme.foreground1, theme.background1, 0.5);
    let b = (20..100).find(|&x| buffer[(x, 2)].symbol() == "B").unwrap();
    assert_eq!(
        (buffer[(b, 2)].fg, buffer[(b, 2)].bg),
        (dimmed, theme.background1)
    );
    assert!(!buffer[(b, 2)].modifier.contains(Modifier::BOLD));
}

#[test]
fn search_uses_smart_case() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "/"]);
    type_text(&mut app, "bu");
    assert_eq!(
        lines(&app),
        ["Buy milk", "buy Bread", "[Call mom]", "  [milk the cow]"]
    );
    press(&mut app, &["backspace", "backspace"]);
    type_text(&mut app, "Bu");
    assert_eq!(
        lines(&app),
        ["Buy milk", "[buy Bread]", "[Call mom]", "  [milk the cow]"]
    );
    // an empty query dims nothing and stops expanding
    press(&mut app, &["ctrl+l"]);
    assert_eq!(lines(&app), ["Buy milk", "buy Bread", "Call mom"]);
}

#[test]
fn enter_keeps_the_filter_and_escape_clears_it() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "/", "C", "enter"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.overlay, None);
    assert_eq!(
        lines(&app),
        ["[Buy milk]", "[buy Bread]", "Call mom", "  [milk the cow]"]
    );

    // escape in NORMAL mode clears it
    press(&mut app, &["escape"]);
    assert_eq!(lines(&app), ["Buy milk", "buy Bread", "Call mom"]);

    // escape in the search bar clears it too
    press(&mut app, &["/", "C", "escape"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(lines(&app), ["Buy milk", "buy Bread", "Call mom"]);
}

#[test]
fn the_cursor_skips_rows_that_dont_match() {
    let (store, _) = sample();
    let mut app = app(store);
    press(
        &mut app,
        &["j", "tab", "j", "/", "m", "i", "l", "k", "enter"],
    );
    assert_eq!(cursor_name(&app).as_deref(), Some("Buy milk"));
    press(&mut app, &["j"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("milk the cow"));
    press(&mut app, &["j"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("milk the cow"));
    press(&mut app, &["k"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Buy milk"));
    press(&mut app, &["G"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("milk the cow"));
    press(&mut app, &["g", "g"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Buy milk"));
}

#[test]
fn search_mode_blocks_key_bindings() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "/", "j", "x", "x", "tab"]);
    assert_eq!(app.mode, Mode::Search);
    assert_eq!(app.focus, Focus::Todos);
    assert_eq!(cursor_name(&app).as_deref(), Some("Buy milk"));
    let Some(BarOverlay::Search { input, .. }) = &app.overlay else {
        panic!("no search bar");
    };
    assert_eq!(input.value(), "jxx\t");
    assert_eq!(todo_lines(&app).len(), 4);
}

#[test]
fn search_filters_only_the_focused_tree_and_each_todo_tree_keeps_its_own() {
    let (mut store, [_, beta]) = sample();
    store
        .add_todo(TodoParent::Workspace(beta), "beta todo")
        .unwrap();
    let mut app = app(store);

    // the workspace tree: every workspace shows expanded
    press(&mut app, &["j", "/", "a", "enter"]);
    assert_eq!(lines(&app), ["Alpha", "  [Sub]", "Beta"]);
    // the todo pane isn't filtered
    assert_eq!(todo_lines(&app), ["Buy milk", "buy Bread", "Call mom"]);
    press(&mut app, &["escape"]);

    press(&mut app, &["tab", "j", "/", "C", "enter", "tab", "j"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Beta"));
    press(&mut app, &["tab", "j"]);
    assert_eq!(lines(&app), ["beta todo"]);
    press(&mut app, &["tab", "k", "tab"]);
    assert_eq!(
        lines(&app),
        ["[Buy milk]", "[buy Bread]", "Call mom", "  [milk the cow]"]
    );
}

#[test]
fn search_and_sort_need_a_highlighted_item() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "/"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No item selected".into()))
    );
    press(&mut app, &["ctrl+s"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No item selected".into()))
    );
}

#[test]
fn a_notification_dismisses_the_search_bar() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "/", "A"]);
    app.notify(Level::Info, "hello");
    assert_eq!(app.mode, Mode::Normal);
    // keys run actions again; the filter stays until cleared
    press(&mut app, &["j"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Alpha"));
    press(&mut app, &["escape", "j"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Beta"));
}

#[test]
fn the_sort_bar_highlights_the_selected_key() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "ctrl+s", "right", "right"]);
    assert_eq!(app.mode, Mode::Sort);
    let buffer = render(&mut app, 100, 10);
    insta::assert_snapshot!(text(&buffer));
    assert_eq!(
        bar_line(&buffer),
        " reverse  description  due  effort  recurrence  urgency  pending"
    );

    let theme = Theme::nord();
    let start = " reverse  description ".len() as u16;
    for x in 0..100 {
        let cell = &buffer[(x, 9)];
        let bg = if (start..start + 5).contains(&x) {
            theme.secondary
        } else {
            theme.background2
        };
        assert_eq!((cell.fg, cell.bg), (theme.foreground3, bg), "column {x}");
    }

    // the selection stops at the ends
    press(&mut app, &["left", "left", "left"]);
    let Some(BarOverlay::Sort(bar)) = &app.overlay else {
        panic!("no sort bar");
    };
    assert_eq!(bar.selected, 0);
    press(&mut app, &["right"; 10]);
    let Some(BarOverlay::Sort(bar)) = &app.overlay else {
        panic!("no sort bar");
    };
    assert_eq!(bar.selected, 6);
}

#[test]
fn workspaces_sort_by_reverse_or_description() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "ctrl+s"]);
    let buffer = render(&mut app, 100, 10);
    assert_eq!(bar_line(&buffer), " reverse  description");
    press(&mut app, &["enter"]);
    assert_eq!(lines(&app), ["Beta", "Alpha"]);
    // the cursor stays on the same workspace
    assert_eq!(cursor_name(&app).as_deref(), Some("Alpha"));
    press(&mut app, &["ctrl+s", "right", "enter"]);
    assert_eq!(lines(&app), ["Alpha", "Beta"]);
}

#[test]
fn sorting_saves_the_siblings_order_and_escape_cancels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    let mut store = Store::open(&path).unwrap();
    let ws = store.add_workspace(None, "w").unwrap();
    for name in ["c", "a", "b"] {
        store.add_todo(TodoParent::Workspace(ws), name).unwrap();
    }
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "ctrl+s", "right", "escape"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(todo_lines(&app), ["c", "a", "b"]);

    // the sort mode blocks bindings
    press(&mut app, &["ctrl+s", "j", "x", "x", "right", "enter"]);
    assert_eq!(todo_lines(&app), ["a", "b", "c"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("c"));

    let store = Store::open(&path).unwrap();
    let names: Vec<String> = store
        .workspace_todos(ws)
        .into_iter()
        .map(|id| store.todo(id).unwrap().description.clone())
        .collect();
    assert_eq!(names, ["a", "b", "c"]);
}

#[test]
fn y_queues_the_description_for_the_system_clipboard() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["y"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No item selected".into()))
    );
    assert_eq!(app.take_clipboard_text(), None);
    app.overlay = None;

    press(&mut app, &["j", "y"]);
    assert_eq!(app.take_clipboard_text().as_deref(), Some("Alpha"));
    assert_eq!(app.take_clipboard_text(), None);
    assert_eq!(
        notification(&app),
        Some((Level::Info, "Copied to clipboard".into()))
    );
    press(&mut app, &["tab", "j", "j", "y"]);
    assert_eq!(app.take_clipboard_text().as_deref(), Some("buy Bread"));
}

#[test]
fn a_todo_copied_in_one_workspace_pastes_into_another() {
    let (mut store, [_, beta]) = sample();
    for name in ["one", "two"] {
        store.add_todo(TodoParent::Workspace(beta), name).unwrap();
    }
    let mut app = app(store);
    press(&mut app, &["j", "tab", "G", "Y"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Call mom"));
    assert_eq!(
        notification(&app),
        Some((Level::Info, "Todo was copied to clipboard".into()))
    );

    // into Beta, below "one"
    press(&mut app, &["tab", "j", "tab", "j", "p"]);
    assert_eq!(todo_lines(&app), ["one", "Call mom", "two"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Call mom"));
    press(&mut app, &["z"]);
    assert_eq!(
        todo_lines(&app),
        ["one", "Call mom", "  milk the cow", "two"]
    );
    let copy = app.current_todo().unwrap();
    let child = app.store.children(Node::Todo(copy))[0];
    assert!(app.store.todo(child).unwrap().due.is_some());

    // above "one"
    press(&mut app, &["g", "g", "P"]);
    assert_eq!(
        todo_lines(&app),
        ["Call mom", "one", "Call mom", "  milk the cow", "two"]
    );

    // among children: as a sibling of the highlighted child
    press(&mut app, &["G", "k", "p", "z"]);
    assert_eq!(
        todo_lines(&app),
        [
            "Call mom",
            "one",
            "Call mom",
            "  milk the cow",
            "  Call mom",
            "    milk the cow",
            "two"
        ]
    );
}

#[test]
fn pasting_a_pending_todo_under_a_completed_one_reopens_it() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "Y", "G", "z", "G", "c"]);
    let cow = app.current_todo().unwrap();
    // "milk the cow" completed, so "Call mom" completed too
    let call = app.store.todo(cow).unwrap().parent_todo.unwrap();
    assert!(!app.store.todo(call).unwrap().pending);
    press(&mut app, &["p"]);
    assert!(app.store.todo(call).unwrap().pending);
}

#[test]
fn a_workspace_copy_brings_its_sub_workspaces_todos_and_sub_todos() {
    let (store, [alpha, _]) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "Y"]);
    assert_eq!(
        notification(&app),
        Some((Level::Info, "Workspace was copied to clipboard".into()))
    );
    press(&mut app, &["G", "p"]);
    assert_eq!(lines(&app), ["Alpha", "Beta", "Alpha"]);
    let new = app.current_workspace().unwrap();
    assert_ne!(new, alpha);
    assert_eq!(
        app.store.copy_workspace(new),
        app.store.copy_workspace(alpha)
    );
    press(&mut app, &["tab", "G", "z"]);
    assert_eq!(
        todo_lines(&app),
        ["Buy milk", "buy Bread", "Call mom", "  milk the cow"]
    );

    // the todo clipboard is separate
    press(&mut app, &["tab", "g", "g", "P"]);
    assert_eq!(lines(&app), ["Alpha", "Alpha", "Beta", "Alpha"]);
    press(&mut app, &["tab", "p"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No model in clipboard".into()))
    );
}

#[test]
fn pasting_into_an_empty_tree_adds_the_first_item() {
    let (mut store, [_, beta]) = sample();
    let empty = store.add_workspace(None, "Empty").unwrap();
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j", "Y", "tab", "G"]);
    assert_eq!(app.current_workspace(), Some(empty));
    press(&mut app, &["tab", "p"]);
    assert_eq!(todo_lines(&app), ["Buy milk"]);
    assert_eq!(cursor_name(&app).as_deref(), Some("Buy milk"));
    let _ = beta;
}

#[test]
fn nothing_copied_yet_is_an_error() {
    let (store, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "p"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No model in clipboard".into()))
    );
    assert_eq!(lines(&app), ["Alpha", "Beta"]);
    let _ = Node::Todo(0);
}
