//! What panes look like when their rows don't fit: a `11/100` counter, and titles
//! cut short with `…`. Compared cell by cell with Python dooit.

mod common;

use common::{app, press, render, text};
use dooit::store::{Store, TodoParent};
use dooit::theme::Theme;

/// "Alpha" with 20 todos, then 15 more workspaces
fn crowded() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let alpha = store.add_workspace(None, "Alpha").unwrap();
    for i in 1..=20 {
        store
            .add_todo(TodoParent::Workspace(alpha), &format!("Todo {i}"))
            .unwrap();
    }
    for i in 1..=15 {
        store.add_workspace(None, &format!("Space {i}")).unwrap();
    }
    store
}

#[test]
fn overflowing_panes_show_where_the_cursor_is() {
    let mut app = app(crowded());
    press(&mut app, &["j", "tab"]);
    let buffer = render(&mut app, 100, 12);
    insta::assert_snapshot!(text(&buffer));
    let screen = text(&buffer);
    let bottom = screen.lines().nth(10).unwrap();
    // workspaces: the 1st of 16 rows; todos: none highlighted yet, 20 rows
    assert!(bottom.contains("━ 1/16 ━┛"), "{bottom}");
    assert!(bottom.contains("━ -/20 ━┛"), "{bottom}");

    // styled like the title: a pill in the border colour
    let theme = Theme::default();
    let (x, _) = bottom.char_indices().find(|(_, c)| *c == '1').unwrap();
    let x = bottom[..x].chars().count() as u16;
    assert_eq!(buffer[(x, 10)].bg, theme.background3);
}

#[test]
fn the_counter_follows_the_cursor() {
    let mut app = app(crowded());
    press(&mut app, &["j", "tab", "G"]);
    let screen = text(&render(&mut app, 100, 12));
    assert!(screen.lines().nth(10).unwrap().contains(" 20/20 "));
    assert!(screen.contains("Todo 20"));
}

#[test]
fn panes_that_fit_have_no_counter() {
    let mut app = app(crowded());
    press(&mut app, &["j"]);
    let screen = text(&render(&mut app, 100, 30));
    assert!(!screen.contains("/16"), "{screen}");
}

#[test]
fn narrow_titles_end_with_an_ellipsis() {
    let mut store = Store::open_in_memory().unwrap();
    store.add_workspace(None, "Alpha").unwrap();
    let mut app = app(store);
    let buffer = render(&mut app, 60, 6);
    let top = text(&buffer).lines().next().unwrap().to_string();
    assert!(top.starts_with("┏━ Works… ━┓"), "{top}");

    // no room for any text: no title at all
    let buffer = render(&mut app, 30, 6);
    let top = text(&buffer).lines().next().unwrap().to_string();
    assert!(top.starts_with("┏━━━━┓"), "{top}");
}

#[test]
fn narrow_rows_cut_long_words_like_python() {
    // too narrow for the counter, so only the rows show
    let mut app = app(crowded());
    let buffer = render(&mut app, 40, 12);
    let pane: Vec<String> = text(&buffer)
        .lines()
        .take(11)
        .map(|l| l.chars().take(8).collect())
        .collect();
    assert_eq!(
        pane,
        [
            "┏━ W… ━┓",
            "┃      ┃",
            "┃  A…  ┃",
            "┃  S…  ┃",
            "┃  1   ┃",
            "┃  S…  ┃",
            "┃  2   ┃",
            "┃  S…  ┃",
            "┃  3   ┃",
            "┃      ┃",
            "┗━━━━━━┛",
        ]
    );

    // at 6 columns there's no room left for the description
    let buffer = render(&mut app, 30, 12);
    let row: String = text(&buffer)
        .lines()
        .nth(2)
        .unwrap()
        .chars()
        .take(6)
        .collect();
    assert_eq!(row, "┃    ┃");
}
