mod common;

use common::{app, press, render, text};
use dooit::store::{Node, Store};
use dooit::theme::{Theme, blend};
use ratatui::style::Color;

fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    store.add_workspace(Some(work), "Dooit").unwrap();
    store.add_workspace(None, "Home").unwrap();
    store
}

#[test]
fn empty_workspace_pane() {
    let mut app = app(Store::open_in_memory().unwrap());
    let buffer = render(&mut app, 100, 12);
    insta::assert_snapshot!(text(&buffer));
}

#[test]
fn focused_pane_with_a_highlighted_workspace() {
    let mut app = app(sample());
    press(&mut app, &["j"]);
    let buffer = render(&mut app, 100, 12);
    insta::assert_snapshot!(text(&buffer));

    let theme = Theme::nord();
    // focused border and title
    assert_eq!(buffer[(0, 0)].fg, theme.primary);
    assert_eq!(buffer[(2, 0)].bg, theme.primary);
    assert_eq!(buffer[(2, 0)].fg, theme.background1);
    // highlighted row covers the content width, inside the padding
    let highlight = blend(theme.secondary, theme.background1, 0.4);
    assert_eq!(buffer[(2, 2)].bg, highlight);
    assert_eq!(buffer[(9, 2)].bg, highlight);
    assert_eq!(buffer[(1, 2)].bg, theme.background1);
    // text starts after border, padding and the column's own space
    assert_eq!(buffer[(3, 2)].symbol(), "W");
}

#[test]
fn unfocused_pane_keeps_a_dim_highlight() {
    let mut app = app(sample());
    press(&mut app, &["j"]);
    app.focus = dooit::app::Focus::Todos;
    let buffer = render(&mut app, 100, 12);

    let theme = Theme::nord();
    assert_eq!(buffer[(0, 0)].fg, theme.background3);
    assert_eq!(buffer[(2, 0)].bg, theme.background3);
    assert_eq!(buffer[(2, 0)].fg, theme.foreground1);
    assert_eq!(buffer[(2, 2)].bg, theme.background3);
}

#[test]
fn expanded_workspaces_are_indented() {
    let mut app = app(sample());
    let work = app.store.children(Node::Workspace(app.store.root()))[0];
    app.expanded.set(dooit::tree::Node::Workspace(work), true);
    let buffer = render(&mut app, 100, 12);
    insta::assert_snapshot!(text(&buffer));
}

#[test]
fn the_bar_shows_mode_clock_and_user() {
    let mut app = app(sample());
    let buffer = render(&mut app, 100, 12);
    let theme = Theme::nord();
    let last = text(&buffer).lines().last().unwrap().to_string();
    assert!(last.starts_with(" NORMAL  "), "{last}");
    assert!(last.ends_with("  10:30:00   tester "), "{last}");
    assert_eq!(last.chars().count(), 100);
    assert_eq!(buffer[(0, 11)].bg, theme.primary);
    assert_eq!(buffer[(10, 11)].bg, theme.background2);
    assert_eq!(buffer[(99, 11)].bg, theme.secondary);
    assert_ne!(buffer[(0, 11)].bg, Color::Reset);
}

#[test]
fn workspaces_count_their_open_todos_dimly() {
    use dooit::store::TodoParent;
    let mut store = sample();
    let home = store.workspaces().find(|w| w.description == "Home");
    let home = TodoParent::Workspace(home.unwrap().id);
    store.add_todo(home, "Water plants").unwrap();
    let done = store.add_todo(home, "Fix the tap").unwrap();
    let mut todo = store.todo(done).unwrap().clone();
    todo.pending = false;
    store.save_todo(todo).unwrap();
    let mut app = app(store);
    let buffer = render(&mut app, 100, 12);

    // Home has one todo left; Work has only a sub-workspace, so no count
    let lines: Vec<String> = text(&buffer).lines().map(String::from).collect();
    assert!(lines[2].contains("Work   "), "{}", lines[2]);
    assert!(lines[3].contains("Home (1)"), "{}", lines[3]);
    let x = lines[3].chars().position(|c| c == '(').unwrap() as u16;
    // dim: a colour halfway to the background
    let (count, name) = (&buffer[(x, 3)], &buffer[(x - 2, 3)]);
    assert_eq!(count.fg, dooit::theme::blend(name.fg, count.bg, 0.5));
}
