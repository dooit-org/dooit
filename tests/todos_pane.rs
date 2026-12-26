mod common;

use chrono::NaiveDateTime;
use common::{app, press, render, text};
use dooit::app::{App, Focus};
use dooit::keys::Binding;
use dooit::store::{Id, Store, Todo, TodoParent};
use dooit::theme::{Theme, blend};
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

fn at(value: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").unwrap()
}

fn add(
    store: &mut Store,
    parent: TodoParent,
    description: &str,
    edit: impl FnOnce(&mut Todo),
) -> Id {
    let id = store.add_todo(parent, description).unwrap();
    let mut todo = store.todo(id).unwrap().clone();
    edit(&mut todo);
    store.save_todo(todo).unwrap();
    id
}

/// A workspace with nested todos in every status, some with empty values
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    store.add_workspace(None, "Home").unwrap();
    let ws = TodoParent::Workspace(work);

    let parent = add(&mut store, ws, "Pending with time", |t| {
        t.due = Some(at("2030-01-02 14:30"));
        t.urgency = 2;
    });
    let child = add(&mut store, TodoParent::Todo(parent), "Child done", |t| {
        t.pending = false;
    });
    add(
        &mut store,
        TodoParent::Todo(child),
        "Grandchild overdue",
        |t| {
            t.due = Some(at("2020-01-01 09:05"));
        },
    );
    add(&mut store, ws, "Overdue", |t| {
        t.due = Some(at("2020-05-06 00:00"));
        t.urgency = 4;
    });
    add(&mut store, ws, "No urgency", |t| t.urgency = 0);
    add(&mut store, ws, "Done but past due", |t| {
        t.due = Some(at("2020-12-24 00:00"));
        t.urgency = 3;
        t.pending = false;
    });
    store
}

/// Finds where `needle` starts on screen
fn find(buffer: &Buffer, needle: &str) -> (u16, u16) {
    for (y, line) in text(buffer).lines().enumerate() {
        if let Some(byte) = line.find(needle) {
            return (line[..byte].chars().count() as u16, y as u16);
        }
    }
    panic!("{needle:?} isn't on screen");
}

#[test]
fn nested_todos_with_every_status_and_empty_values() {
    let mut app = app(sample());
    app.settings.expand_todos = true;
    app.formats.todo.due.casual = false;
    // highlight Work, focus the todos, highlight "No urgency"
    press(&mut app, &["j", "tab", "j", "j", "j", "j", "j"]);
    let buffer = render(&mut app, 100, 14);
    insta::assert_snapshot!(text(&buffer));

    let theme = Theme::nord();
    // focused border and title
    let (x, y) = find(&buffer, " Todos ");
    assert_eq!(buffer[(x, y)].bg, theme.primary);
    assert_eq!(buffer[(x, y)].fg, theme.background1);
    assert_eq!(buffer[(20, 0)].fg, theme.primary);

    // status letters
    let (x, y) = find(&buffer, "o  Pending");
    assert_eq!(buffer[(x, y)].fg, theme.yellow);
    assert!(buffer[(x, y)].modifier.contains(Modifier::BOLD));
    let (x, y) = find(&buffer, "x  Child");
    assert_eq!(buffer[(x, y)].fg, theme.green);
    let (x, y) = find(&buffer, "!  Grandchild");
    assert_eq!(buffer[(x, y)].fg, theme.red);
    let (x, y) = find(&buffer, "x  Done");
    assert_eq!(buffer[(x, y)].fg, theme.green);

    // urgency colours
    let (x, y) = find(&buffer, "!2");
    assert_eq!(buffer[(x, y)].fg, theme.yellow);
    assert!(buffer[(x, y)].modifier.contains(Modifier::BOLD));
    let (x, y) = find(&buffer, "!4");
    assert_eq!(buffer[(x, y)].fg, theme.red);
    let (x, y) = find(&buffer, "!3");
    assert_eq!(buffer[(x, y)].fg, theme.orange);

    // descriptions and dates are plain text
    let (x, y) = find(&buffer, "2030-01-02");
    assert_eq!(buffer[(x, y)].fg, theme.foreground3);
    assert!(buffer[(x, y)].modifier.is_empty());

    // an empty value is a dim "-", here on the bold highlighted row
    let (dx, y) = find(&buffer, "No urgency");
    let highlight = blend(theme.secondary, theme.background1, 0.4);
    let dashes: Vec<u16> = (0..100)
        .filter(|&x| buffer[(x, y)].symbol() == "-")
        .collect();
    assert_eq!(dashes.len(), 2, "due and urgency");
    for x in dashes {
        let cell = &buffer[(x, y)];
        assert_eq!(cell.bg, highlight);
        // dim as a colour halfway to the background
        assert!(cell.modifier.contains(Modifier::BOLD));
        assert_eq!(cell.fg, blend(buffer[(dx, y)].fg, highlight, 0.5));
    }
}

#[test]
fn empty_cells_show_the_empty_text_and_the_lowest_urgency_can_hide() {
    let mut app = app(sample());
    let work = app.store.workspaces().find(|w| w.description == "Work");
    let work = TodoParent::Workspace(work.unwrap().id);
    add(&mut app.store, work, "Lowest", |_| {});
    app.formats.todo.urgency.hide_lowest = true;
    app.formats.empty = "?".into();
    press(&mut app, &["j", "tab"]);
    let buffer = render(&mut app, 100, 14);
    let row = |needle| {
        let (_, y) = find(&buffer, needle);
        text(&buffer).lines().nth(y as usize).unwrap().to_string()
    };
    // urgency 1 is blank like any other empty cell, in the same dim text
    assert_eq!(row("Lowest").matches('?').count(), 2, "{}", row("Lowest"));
    assert!(!row("Lowest").contains("!1"));
    let (x, y) = find(&buffer, "?");
    let (lx, ly) = find(&buffer, "Lowest");
    let faded = blend(buffer[(lx, ly)].fg, buffer[(x, y)].bg, 0.5);
    assert_eq!(buffer[(x, y)].fg, faded);
    assert_eq!(row("No urgency").matches('?').count(), 2);

    // "" leaves them blank
    app.formats.empty = String::new();
    let buffer = render(&mut app, 100, 14);
    let (_, y) = find(&buffer, "Lowest");
    let line = text(&buffer).lines().nth(y as usize).unwrap().to_string();
    assert!(!line.contains(['?', '-']), "{line}");
}

#[test]
fn unfocused_todos_pane() {
    let mut app = app(sample());
    press(&mut app, &["j", "tab", "j", "tab"]);
    assert_eq!(app.focus, Focus::Workspaces);
    let buffer = render(&mut app, 100, 14);

    let theme = Theme::nord();
    let (x, y) = find(&buffer, " Todos ");
    assert_eq!(buffer[(x, y)].bg, theme.background3);
    assert_eq!(buffer[(x, y)].fg, theme.foreground1);
    assert_eq!(buffer[(20, 0)].fg, theme.background3);

    // the highlighted todo stays marked, not bold
    let (x, y) = find(&buffer, "Pending with time");
    assert_eq!(buffer[(x, y)].bg, theme.background3);
    assert_eq!(buffer[(x, y)].fg, theme.foreground3);
    assert!(!buffer[(x, y)].modifier.contains(Modifier::BOLD));
    // coloured columns keep their colour
    assert_eq!(buffer[(x - 3, y)].fg, theme.yellow);
}

#[test]
fn collapsed_todos_hide_their_children() {
    let mut app = app(sample());
    press(&mut app, &["j"]);
    let buffer = render(&mut app, 100, 14);
    let screen = text(&buffer);
    assert!(screen.contains("Pending with time"));
    assert!(!screen.contains("Child done"));
}

#[test]
fn fixed_columns_are_as_wide_as_their_widest_value() {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    add(&mut store, TodoParent::Workspace(work), "a", |t| {
        t.due = Some(at("2030-01-02 00:00"));
    });
    add(&mut store, TodoParent::Workspace(work), "b", |_| {});
    let mut app = app(store);
    // the workspace counts would wrap in this narrow pane
    app.formats.workspace.description.format_with_children = None;
    app.formats.todo.due.casual = false;
    press(&mut app, &["j"]);
    let buffer = render(&mut app, 60, 8);
    let screen = text(&buffer);
    let rows: Vec<&str> = screen.lines().skip(2).take(2).collect();
    // status 1 wide plus a space, due 10, urgency 2
    assert_eq!(
        rows[0],
        "┃  Work    ┃┃  o  a                         2030-01-02 !1  ┃"
    );
    assert_eq!(
        rows[1],
        "┃          ┃┃  o  b                             -      !1  ┃"
    );
}

#[test]
fn a_workspace_without_todos() {
    let mut app = app(sample());
    press(&mut app, &["j", "j"]);
    let buffer = render(&mut app, 100, 14);
    insta::assert_snapshot!(text(&buffer));
}

#[test]
fn empty_panes_say_which_key_adds_an_item() {
    let screen = |app: &mut App| text(&render(app, 120, 14));
    // wrapped in a narrow pane
    let mut app = app(Store::open_in_memory().unwrap());
    let shown = screen(&mut app);
    assert!(shown.contains("┃  No workspaces yet:  ┃"), "{shown}");
    assert!(shown.contains("┃  press a to add one  ┃"), "{shown}");

    let mut app = App::new(sample());
    press(&mut app, &["j", "j"]);
    assert!(screen(&mut app).contains(" No todos yet: press a to add one "));
    // the key the user bound, or none
    app.keys.unbind("a");
    app.keys.bind("<ctrl+n>", Binding::action("add_sibling"));
    assert!(screen(&mut app).contains(" No todos yet: press <ctrl+n> to add one "));
    app.keys.unbind("<ctrl+n>");
    assert!(screen(&mut app).contains("   No todos yet   "));
    assert!(!screen(&mut app).contains("press"));
}

#[test]
fn the_dashboard_shows_until_a_workspace_is_highlighted() {
    let mut app = app(sample());
    let buffer = render(&mut app, 100, 14);
    insta::assert_snapshot!(text(&buffer));

    let theme = Theme::nord();
    assert_eq!(buffer[(20, 0)].fg, theme.background3);
    assert_eq!(buffer[(21, 0)].symbol(), "━", "no title");
    let (x, y) = find(&buffer, "Welcome to Dooit!");
    assert_eq!(buffer[(x, y)].fg, theme.foreground3);
    assert_eq!(buffer[(x, y)].bg, theme.background1);
}

#[test]
fn dashboard_lines_come_from_the_app() {
    let mut app = app(sample());
    // the workspace counts would wrap in this narrow pane
    app.formats.workspace.description.format_with_children = None;
    app.dashboard.lines = vec!["one".into(), "three".into()];
    let buffer = render(&mut app, 60, 9);
    let screen = text(&buffer);
    let lines: Vec<&str> = screen.lines().collect();
    // 6 inner rows, 2 lines: 2 above, 2 below; odd spare columns go right
    assert_eq!(
        lines[3],
        "┃  Home    ┃┃                     one                      ┃"
    );
    assert_eq!(
        lines[4],
        "┃          ┃┃                    three                     ┃"
    );
}

#[test]
fn tree_guides_go_on_past_wrapped_descriptions() {
    let mut store = Store::open_in_memory().unwrap();
    let ws = store.add_workspace(None, "Home").unwrap();
    let parent = add(
        &mut store,
        TodoParent::Workspace(ws),
        "A parent whose words wrap",
        |_| {},
    );
    let first = TodoParent::Todo(parent);
    let child = add(&mut store, first, "A first child that wraps too", |_| {});
    add(&mut store, TodoParent::Todo(child), "Grandchild", |_| {});
    add(&mut store, first, "Last", |_| {});
    let mut app = app(store);
    // the workspace counts would wrap in this narrow pane
    app.formats.workspace.description.format_with_children = None;
    app.settings.expand_todos = true;
    press(&mut app, &["j"]);
    let screen = text(&render(&mut app, 40, 12));
    let rows: Vec<&str> = screen.lines().skip(2).take(6).collect();
    assert_eq!(
        rows,
        [
            "┃  Ho  ┃┃  o  A parent whose     - !1  ┃",
            "┃  me  ┃┃  │  words wrap               ┃",
            "┃      ┃┃  ├─ o  A first child   - !1  ┃",
            "┃      ┃┃  │ │   that wraps too        ┃",
            "┃      ┃┃  │ └─ o  Grandchild    - !1  ┃",
            "┃      ┃┃  └─ o  Last            - !1  ┃",
        ]
    );
    // faint, and so are the guides on wrapped lines
    let buffer = render(&mut app, 40, 12);
    let faint = Theme::nord().background3;
    assert_eq!((buffer[(11, 4)].symbol(), buffer[(11, 4)].fg), ("├", faint));
    assert_eq!((buffer[(13, 5)].symbol(), buffer[(13, 5)].fg), ("│", faint));
}

#[test]
fn nested_rows_move_right_as_a_whole_like_python() {
    let mut app = app(sample());
    app.settings.expand_todos = true;
    press(&mut app, &["j"]);
    let screen = text(&render(&mut app, 100, 14));
    let rows: Vec<&str> = screen.lines().skip(2).take(3).collect();
    // the status moves with the description, 2 per level and a gap that
    // the tree guides draw in
    assert!(rows[0].contains("┃  o  Pending with time"), "{}", rows[0]);
    assert!(rows[1].contains("┃  └─ x  Child done"), "{}", rows[1]);
    assert!(
        rows[2].contains("┃    └─ !  Grandchild overdue"),
        "{}",
        rows[2]
    );
    // the columns on the right stay lined up
    let due = |row: &str| {
        let byte = row.find("!1").or_else(|| row.find("!2")).unwrap();
        row[..byte].chars().count()
    };
    assert_eq!(due(rows[0]), due(rows[1]));
    assert_eq!(due(rows[1]), due(rows[2]));
}

#[test]
fn dim_text_is_drawn_as_a_faded_colour_not_the_faint_attribute() {
    // many terminals ignore faint on true colours, so `[dim]` (here the
    // workspace count and the bar's `? help`) blends toward the background
    let mut app = app(sample());
    let buffer = render(&mut app, 100, 14);
    let (x, y) = find(&buffer, "Work (");
    let (name, count) = (&buffer[(x, y)], &buffer[(x + 5, y)]);
    assert!(!count.modifier.contains(Modifier::DIM));
    assert_eq!(count.fg, blend(name.fg, count.bg, 0.5));
    let (x, y) = find(&buffer, "? help");
    assert!(!buffer[(x, y)].modifier.contains(Modifier::DIM));
    assert_ne!(buffer[(x, y)].fg, buffer[(x - 3, y)].fg);
}
