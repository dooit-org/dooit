mod common;

use chrono::{NaiveDateTime, TimeDelta};
use common::{app, now, press, render, render_cursor, text};
use dooit::app::{App, BarOverlay, Mode};
use dooit::format::TodoColumn;
use dooit::keys::Binding;
use dooit::notify::Level;
use dooit::store::{Id, Store, TodoParent, decode_datetime};
use dooit::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

fn at(value: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").unwrap()
}

/// A workspace "Work" with two todos, the first due with a time
fn sample() -> (Store, Id, Id) {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    let first = store
        .add_todo(TodoParent::Workspace(work), "Buy milk")
        .unwrap();
    let mut todo = store.todo(first).unwrap().clone();
    todo.due = Some(at("2030-01-02 14:30"));
    store.save_todo(todo).unwrap();
    store
        .add_todo(TodoParent::Workspace(work), "Call mom")
        .unwrap();
    (store, work, first)
}

/// An app with the first todo of "Work" highlighted in the focused todo pane
fn on_first_todo(store: Store) -> App {
    let mut app = app(store);
    press(&mut app, &["j", "tab", "j"]);
    app
}

/// Types each character of `text` as a key press
fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&c.to_string());
    }
}

fn bar_line(buffer: &Buffer) -> String {
    text(buffer).lines().last().unwrap().to_string()
}

fn notification(app: &App) -> Option<(Level, String)> {
    let Some(BarOverlay::Notification(n)) = &app.overlay else {
        return None;
    };
    let message = n.message.spans.iter().map(|s| s.content.as_ref()).collect();
    Some((n.level, message))
}

#[test]
fn editing_a_description_in_place() {
    let (store, _, first) = sample();
    let mut app = on_first_todo(store);
    press(&mut app, &["i"]);
    assert_eq!(app.mode, Mode::Insert);
    press(&mut app, &["ctrl+l"]);
    type_text(&mut app, "Buy [b]oat[/b] milk");
    press(&mut app, &["left", "left", "left", "left", "left"]);

    let (buffer, cursor) = render_cursor(&mut app, 100, 8);
    insta::assert_snapshot!(text(&buffer));
    // the terminal cursor sits on the space before "milk"; the text doesn't move
    let screen = text(&buffer);
    let (y, row) = screen
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("Buy [b]"))
        .unwrap();
    let x = row.chars().position(|c| c == 'B').unwrap() + 14;
    assert_eq!(cursor, Some((x as u16, y as u16)));

    // INSERT shows in the mode segment, on secondary
    let theme = Theme::nord();
    assert!(bar_line(&buffer).starts_with(" INSERT "));
    assert_eq!(buffer[(1, 7)].bg, theme.secondary);
    assert_eq!(buffer[(1, 7)].fg, theme.background1);

    press(&mut app, &["enter"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.store.todo(first).unwrap().description,
        "Buy [b]oat[/b] milk"
    );
    let (buffer, cursor) = render_cursor(&mut app, 100, 8);
    assert!(bar_line(&buffer).starts_with(" NORMAL "));
    assert_eq!(cursor, None);
}

/// The character under the terminal cursor, or before it when it's past the end
fn under_cursor(app: &mut App, width: u16) -> (String, String) {
    let (buffer, cursor) = render_cursor(app, width, 12);
    let (x, y) = cursor.expect("the cursor shows while editing");
    let before = buffer[(x - 1, y)].symbol().to_string();
    (buffer[(x, y)].symbol().to_string(), before)
}

#[test]
fn the_cursor_follows_a_wrapped_description() {
    let (store, _, _) = sample();
    let mut app = on_first_todo(store);
    let text = "Pick up the dry cleaning before the shop closes at six";
    press(&mut app, &["i", "ctrl+l"]);
    type_text(&mut app, text);
    // a narrow pane wraps the description over several lines
    let (_, before) = under_cursor(&mut app, 50);
    assert_eq!(before, "x");
    press(&mut app, &["home"]);
    for (i, c) in text.char_indices() {
        let (at, before) = under_cursor(&mut app, 50);
        match c {
            // a space where the line breaks isn't drawn: the cursor follows
            // the word before it, or sits on it
            ' ' => assert!(at == " " || before == text[..i].chars().last().unwrap().to_string()),
            _ => assert_eq!(at, c.to_string(), "at {i}"),
        }
        press(&mut app, &["right"]);
    }
}

#[test]
fn escape_saves_too() {
    let (store, _, first) = sample();
    let mut app = on_first_todo(store);
    press(&mut app, &["i", "ctrl+w"]);
    type_text(&mut app, "eggs ");
    press(&mut app, &["escape"]);
    // saved trimmed, like Python
    assert_eq!(app.store.todo(first).unwrap().description, "Buy eggs");
}

#[test]
fn editing_a_workspace_description() {
    let (store, work, _) = sample();
    let mut app = app(store);
    press(&mut app, &["j", "i", "end", "s"]);
    let (buffer, cursor) = render_cursor(&mut app, 100, 8);
    let screen = text(&buffer);
    let (y, row) = screen
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("Works "))
        .unwrap();
    let x = row.chars().position(|c| c == 'W').unwrap() + 5;
    assert_eq!(cursor, Some((x as u16, y as u16)));
    press(&mut app, &["enter"]);
    assert_eq!(app.store.workspace(work).unwrap().description, "Works");
}

#[test]
fn due_editing_reads_dates_and_keeps_the_old_one_on_nonsense() {
    let (store, _, first) = sample();
    let mut app = on_first_todo(store);
    let due = |app: &App| app.store.todo(first).unwrap().due;

    // prefilled with the date, and the time when it isn't midnight
    press(&mut app, &["d"]);
    assert_eq!(
        app.editing.as_ref().unwrap().input.value(),
        "2030-01-02 14:30"
    );
    press(&mut app, &["ctrl+l"]);
    type_text(&mut app, "jan 31 5pm");
    press(&mut app, &["enter"]);
    assert_eq!(due(&app), Some(at("2026-01-31 17:00")));

    // invalid input keeps the old value, quietly
    press(&mut app, &["d", "ctrl+l"]);
    type_text(&mut app, "someday");
    press(&mut app, &["enter"]);
    assert_eq!(due(&app), Some(at("2026-01-31 17:00")));
    assert_eq!(notification(&app), None);

    press(&mut app, &["d"]);
    assert_eq!(
        app.editing.as_ref().unwrap().input.value(),
        "2026-01-31 17:00"
    );
    press(&mut app, &["ctrl+l"]);
    type_text(&mut app, "2027-03-04");
    press(&mut app, &["enter"]);
    assert_eq!(due(&app), Some(at("2027-03-04 00:00")));
    press(&mut app, &["d"]);
    assert_eq!(app.editing.as_ref().unwrap().input.value(), "2027-03-04");

    // empty clears
    press(&mut app, &["ctrl+l", "enter"]);
    assert_eq!(due(&app), None);
}

#[test]
fn the_due_column_grows_while_typing() {
    let (store, _, _) = sample();
    let mut app = on_first_todo(store);
    app.formats.todo.due.casual = false;
    press(&mut app, &["j", "d"]);
    type_text(&mut app, "2027-03-04 10:15 am");
    let (buffer, cursor) = render_cursor(&mut app, 100, 8);
    let screen = text(&buffer);
    let rows: Vec<&str> = screen.lines().skip(2).take(2).collect();
    assert!(rows[1].contains("o  Call mom"), "{}", rows[1]);
    // a cell's width for the cursor past the end
    assert!(rows[1].contains("2027-03-04 10:15 am  !1"), "{}", rows[1]);
    let x = rows[1].chars().position(|c| c == '!').unwrap() - 2;
    assert_eq!(cursor, Some((x as u16, 3)));
    // the other row's value is padded to the same width
    assert!(rows[0].contains("2030-01-02 (14:30)   !1"), "{}", rows[0]);
}

#[test]
fn recurrence_and_effort_need_their_columns_in_the_layout() {
    let (store, _, _) = sample();
    let mut app = on_first_todo(store);
    press(&mut app, &["r"]);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No such column: recurrence".into()))
    );
    let Some(BarOverlay::Notification(n)) = &app.overlay else {
        unreachable!()
    };
    assert!(
        !n.message.spans[0]
            .style
            .add_modifier
            .contains(Modifier::BOLD)
    );
    assert!(
        n.message.spans[1]
            .style
            .add_modifier
            .contains(Modifier::BOLD)
    );

    press(&mut app, &["e"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No such column: effort".into()))
    );
}

#[test]
fn workspaces_only_have_a_description_column() {
    let (store, _, _) = sample();
    let mut app = app(store);
    // nothing highlighted yet: the column is still checked first, like Python
    press(&mut app, &["d"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "No such column: due".into()))
    );
    assert_eq!(app.mode, Mode::Normal);
    // nothing highlighted: nothing to edit
    press(&mut app, &["i"]);
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn recurrence_editing() {
    let (store, _, _) = sample();
    let mut app = on_first_todo(store);
    app.todo_layout.push(TodoColumn::Recurrence);
    app.todo_layout.push(TodoColumn::Effort);
    // the second todo has no due date
    press(&mut app, &["j", "r"]);
    type_text(&mut app, "2w");
    press(&mut app, &["enter"]);

    let second = app.current_todo().unwrap();
    let todo = app.store.todo(second).unwrap();
    assert_eq!(todo.recurrence, Some(TimeDelta::weeks(2)));
    // a recurring todo needs a due date: now
    assert_eq!(todo.due, Some(now()));
    let buffer = render(&mut app, 100, 8);
    assert!(text(&buffer).contains("2w"));

    press(&mut app, &["r"]);
    assert_eq!(app.editing.as_ref().unwrap().input.value(), "2w");
    press(&mut app, &["ctrl+l"]);
    type_text(&mut app, "2y");
    press(&mut app, &["enter"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "Invalid recurrence format".into()))
    );
    assert_eq!(
        app.store.todo(second).unwrap().recurrence,
        Some(TimeDelta::weeks(2))
    );

    // 36 hours shows as its largest whole unit
    press(&mut app, &["r", "ctrl+l"]);
    type_text(&mut app, "36h");
    press(&mut app, &["enter"]);
    let buffer = render(&mut app, 100, 8);
    assert!(text(&buffer).contains("1d"));

    press(&mut app, &["r", "ctrl+l", "enter"]);
    assert_eq!(app.store.todo(second).unwrap().recurrence, None);
}

#[test]
fn effort_editing() {
    let (store, _, first) = sample();
    let mut app = on_first_todo(store);
    app.todo_layout.push(TodoColumn::Effort);
    press(&mut app, &["e"]);
    assert_eq!(app.editing.as_ref().unwrap().input.value(), "0");
    press(&mut app, &["backspace"]);
    type_text(&mut app, "12");
    press(&mut app, &["enter"]);
    assert_eq!(app.store.todo(first).unwrap().effort, 12);

    press(&mut app, &["e"]);
    type_text(&mut app, "x");
    press(&mut app, &["enter"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "Effort must be a whole number".into()))
    );
    assert_eq!(app.store.todo(first).unwrap().effort, 12);
}

#[test]
fn the_edit_action_takes_any_column() {
    let (store, _, first) = sample();
    let mut app = on_first_todo(store);
    app.keys.bind(
        "u",
        Binding {
            args: vec!["urgency".into()],
            ..Binding::action("edit")
        },
    );
    press(&mut app, &["u", "backspace"]);
    type_text(&mut app, "3");
    press(&mut app, &["enter"]);
    assert_eq!(app.store.todo(first).unwrap().urgency, 3);
}

#[test]
fn edits_survive_a_restart_in_python_encodings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    {
        let mut store = Store::open(&path).unwrap();
        let work = store.add_workspace(None, "Work").unwrap();
        store.add_todo(TodoParent::Workspace(work), "t").unwrap();
        let mut app = app(store);
        app.todo_layout = <TodoColumn as strum::IntoEnumIterator>::iter().collect();
        press(&mut app, &["j", "tab", "j"]);
        for (key, value) in [
            ("i", "Ship it"),
            ("d", "2027-01-31 14:30"),
            ("r", "3d"),
            ("e", "5"),
        ] {
            press(&mut app, &[key, "ctrl+l"]);
            type_text(&mut app, value);
            press(&mut app, &["enter"]);
        }
        assert_eq!(notification(&app), None);
    }

    let store = Store::open(&path).unwrap();
    let todo = store.todos().next().unwrap();
    assert_eq!(todo.description, "Ship it");
    assert_eq!(todo.due, decode_datetime("2027-01-31 14:30:00"));
    assert_eq!(todo.recurrence, Some(TimeDelta::days(3)));
    assert_eq!(todo.effort, 5);

    let conn = rusqlite::Connection::open(&path).unwrap();
    let raw: (String, String) = conn
        .query_row("SELECT due, recurrence FROM todo", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(
        raw,
        (
            "2027-01-31 14:30:00.000000".into(),
            "1970-01-04 00:00:00.000000".into()
        )
    );
}

#[test]
fn notifications_replace_the_bar_for_a_second() {
    let (store, _, _) = sample();
    let theme = Theme::nord();
    for (level, bg) in [
        (Level::Info, theme.primary),
        (Level::Warning, theme.yellow),
        (Level::Error, theme.red),
    ] {
        let mut app = app(Store::open_in_memory().unwrap());
        app.notify(level, "Saved");
        let buffer = render(&mut app, 40, 4);
        assert_eq!(bar_line(&buffer), format!(" Saved{}", " ".repeat(34)));
        for x in [0, 1, 39] {
            assert_eq!(buffer[(x, 3)].bg, bg, "{level:?} at {x}");
            assert_eq!(buffer[(x, 3)].fg, theme.background1);
        }
        assert!(buffer[(1, 3)].modifier.is_empty());

        app.fixed_now = Some(now() + TimeDelta::milliseconds(999));
        app.tick();
        assert!(app.overlay.is_some());
        app.fixed_now = Some(now() + TimeDelta::seconds(1));
        app.tick();
        assert!(app.overlay.is_none());
        let buffer = render(&mut app, 40, 4);
        assert!(bar_line(&buffer).starts_with(" NORMAL "));
    }
    drop(store);
}

#[test]
fn action_errors_show_as_error_notifications() {
    let mut app = app(Store::open_in_memory().unwrap());
    app.keys.bind("q", Binding::action("fly"));
    press(&mut app, &["q"]);
    assert_eq!(
        notification(&app),
        Some((Level::Error, "Unknown action: fly".into()))
    );
}

#[test]
fn keys_dont_run_actions_while_editing() {
    let (store, _, first) = sample();
    let mut app = on_first_todo(store);
    press(&mut app, &["i", "ctrl+l"]);
    type_text(&mut app, "jjk");
    press(&mut app, &["tab"]);
    type_text(&mut app, "gg");
    press(&mut app, &["enter"]);
    assert_eq!(app.store.todo(first).unwrap().description, "jjk\tgg");
    assert_eq!(app.current_todo(), Some(first));
}

#[test]
fn pasting_into_the_editor() {
    let (store, _, first) = sample();
    let mut app = on_first_todo(store);
    app.handle_paste("ignored");
    press(&mut app, &["i", "home"]);
    app.handle_paste("Go\nand ");
    press(&mut app, &["enter"]);
    assert_eq!(
        app.store.todo(first).unwrap().description,
        "Go and Buy milk"
    );
}
