//! What panes look like when their rows don't fit: a scrollbar, and titles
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
fn overflowing_panes_get_a_scrollbar() {
    let mut app = app(crowded());
    press(&mut app, &["j", "tab"]);
    let buffer = render(&mut app, 100, 12);
    insta::assert_snapshot!(text(&buffer));

    let theme = Theme::default();
    // workspaces: 16 rows in 7, the thumb ends on its 4th row
    for y in 2..5 {
        assert_eq!(buffer[(17, y)].bg, theme.primary, "row {y}");
    }
    assert_eq!(buffer[(17, 5)].symbol(), "▇");
    assert_eq!(
        (buffer[(17, 5)].fg, buffer[(17, 5)].bg),
        (theme.background3, theme.primary)
    );
    assert_eq!(buffer[(17, 6)].bg, theme.background3);
    // the padding stays right of the scrollbar, and rows stop left of it
    assert_eq!(buffer[(18, 5)].bg, theme.background1);
    assert_eq!(buffer[(16, 2)].bg, theme.background3);
    // no scrollbar on the padding rows
    assert_eq!(buffer[(17, 1)].bg, theme.background1);
    assert_eq!(buffer[(17, 9)].bg, theme.background1);
}

#[test]
fn the_thumb_follows_the_cursor() {
    let mut app = app(crowded());
    press(&mut app, &["j", "tab", "G"]);
    let buffer = render(&mut app, 100, 12);
    let theme = Theme::default();
    assert_eq!(buffer[(97, 8)].bg, theme.primary);
    assert_eq!(buffer[(97, 2)].bg, theme.background3);
    assert!(text(&buffer).contains("Todo 20"));
}

#[test]
fn panes_that_fit_have_no_scrollbar() {
    let mut app = app(crowded());
    press(&mut app, &["j"]);
    let buffer = render(&mut app, 100, 30);
    let theme = Theme::default();
    assert!((1..28).all(|y| buffer[(17, y)].bg != theme.primary));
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
            "┃  …   ┃",
            "┃  … ▃ ┃",
            "┃  1   ┃",
            "┃  …   ┃",
            "┃  2   ┃",
            "┃  …   ┃",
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
