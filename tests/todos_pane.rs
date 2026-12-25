mod common;

use chrono::NaiveDateTime;
use common::{app, press, render, text};
use dooit::app::Focus;
use dooit::store::{Id, Store, Todo, TodoParent};
use dooit::theme::{DIM_FACTOR, TEXTUAL_FOREGROUND, Theme, blend};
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
    let (_, y) = find(&buffer, "No urgency");
    let highlight = blend(theme.secondary, theme.background1, 0.4);
    let dashes: Vec<u16> = (0..100)
        .filter(|&x| buffer[(x, y)].symbol() == "-")
        .collect();
    assert_eq!(dashes.len(), 2, "due and urgency");
    for x in dashes {
        let cell = &buffer[(x, y)];
        assert_eq!(
            cell.fg,
            blend(theme.foreground3, theme.background1, DIM_FACTOR)
        );
        assert_eq!(cell.bg, highlight);
        assert!(cell.modifier.contains(Modifier::BOLD));
        assert!(!cell.modifier.contains(Modifier::DIM));
    }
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

    // the highlighted todo stays marked, in Textual's foreground, not bold
    let (x, y) = find(&buffer, "Pending with time");
    assert_eq!(buffer[(x, y)].bg, theme.background3);
    assert_eq!(buffer[(x, y)].fg, TEXTUAL_FOREGROUND);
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
    press(&mut app, &["j"]);
    let buffer = render(&mut app, 60, 8);
    let screen = text(&buffer);
    let rows: Vec<&str> = screen.lines().skip(2).take(2).collect();
    // status 2 wide (room for the editor cursor), due 11, urgency 2
    assert_eq!(
        rows[0],
        "┃  Work    ┃┃  o  a                        2030-01-02  !1  ┃"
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
fn the_dashboard_shows_until_a_workspace_is_highlighted() {
    let mut app = app(sample());
    let buffer = render(&mut app, 100, 14);
    insta::assert_snapshot!(text(&buffer));

    let theme = Theme::nord();
    assert_eq!(buffer[(20, 0)].fg, theme.background3);
    assert_eq!(buffer[(21, 0)].symbol(), "━", "no title");
    let (x, y) = find(&buffer, "Welcome to Dooit!");
    assert_eq!(buffer[(x, y)].fg, TEXTUAL_FOREGROUND);
    assert_eq!(buffer[(x, y)].bg, theme.background1);
}

#[test]
fn dashboard_lines_come_from_the_app() {
    let mut app = app(sample());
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
