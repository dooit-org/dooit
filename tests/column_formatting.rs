//! Column formatting from `config.toml`: dooit-extras configs 1, 2 and 3
//! written in TOML (`tests/fixtures/extras_config*.toml`), and the default
//! look left alone

mod common;

use chrono::NaiveDateTime;
use common::{app, press, render, style_dump, text};
use dooit::app::App;
use dooit::config;
use dooit::store::{Id, Store, Todo, TodoParent};
use dooit::tree::Node;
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

/// A workspace with sub-workspaces and todos showing every formatter: tags,
/// children, every status, dates today / this year / next year, efforts and
/// a recurrence; a workspace with todos but no sub-workspaces; an empty one
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    store.add_workspace(Some(work), "Meetings").unwrap();
    store.add_workspace(Some(work), "Reports").unwrap();
    let home = store.add_workspace(None, "Home").unwrap();
    store.add_workspace(None, "Empty").unwrap();
    let ws = TodoParent::Workspace(work);

    let trip = add(&mut store, ws, "Plan the trip @travel", |t| {
        t.due = Some(at("2026-12-25 18:00"));
        t.urgency = 2;
        t.effort = 3;
    });
    add(&mut store, TodoParent::Todo(trip), "Book flights", |t| {
        t.pending = false;
    });
    add(&mut store, TodoParent::Todo(trip), "Pack @bags", |t| {
        t.due = Some(at("2027-01-02 00:00"));
    });
    add(&mut store, ws, "Fix [x] in the [b]report[/b]", |t| {
        t.due = Some(at("2026-12-20 00:00"));
        t.urgency = 4;
        t.recurrence = Some(chrono::TimeDelta::days(7));
    });
    add(&mut store, ws, "Send the @weekly notes", |t| {
        t.due = Some(at("2026-12-01 09:00"));
        t.urgency = 1;
        t.effort = 1;
        t.pending = false;
    });
    add(&mut store, ws, "Someday", |t| t.urgency = 0);
    add(
        &mut store,
        TodoParent::Workspace(home),
        "Water plants",
        |_| {},
    );
    store
}

/// Starts dooit the way `launch` does, with this as `config.toml`, which
/// must have no problems
fn started(toml: &str) -> App {
    let (config, mut problems) = config::load_str(toml, None);
    assert!(problems.is_empty(), "{:?}", problems.messages);
    let mut app = app(sample());
    config::apply(&mut app, &config, &mut problems);
    assert!(problems.is_empty(), "{:?}", problems.messages);
    app
}

/// Both trees expanded, the todo pane focused on the first todo
fn scene(app: &mut App) -> Buffer {
    let work = app.store.children(Node::Workspace(app.store.root()))[0];
    app.expanded.set(Node::Workspace(work), true);
    let trip = app.store.workspace_todos(work)[0];
    app.expanded.set(Node::Todo(trip), true);
    press(app, &["j", "tab", "j"]);
    render(app, 100, 13)
}

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn extras_config_1_in_toml() {
    let buffer = scene(&mut started(&fixture("extras_config1.toml")));
    insta::assert_snapshot!(style_dump(&buffer));
}

#[test]
fn extras_config_2_in_toml() {
    let buffer = scene(&mut started(&fixture("extras_config2.toml")));
    insta::assert_snapshot!(style_dump(&buffer));
}

#[test]
fn extras_config_3_in_toml() {
    let buffer = scene(&mut started(&fixture("extras_config3.toml")));
    insta::assert_snapshot!(style_dump(&buffer));
}

#[test]
fn the_default_look_is_unchanged() {
    let mut fresh = app(sample());
    let mut configured = started("");
    assert_eq!(scene(&mut fresh), scene(&mut configured));
    insta::assert_snapshot!(style_dump(&scene(&mut started(""))));
}

#[test]
fn due_dates_are_relative_or_casual_by_default_but_edit_in_full() {
    let mut app = started("");
    let screen = text(&scene(&mut app));
    // within a week relative, further away casual
    for due in [
        "Today (18:00)",
        "5 days ago",
        "Jan 02 '27",
        "Dec 01 (09:00)",
    ] {
        assert!(screen.contains(due), "{due} in\n{screen}");
    }
    press(&mut app, &["d"]);
    let input = app.editing.as_ref().unwrap().input.value();
    assert_eq!(input, "2026-12-25 18:00");
}

#[test]
fn typed_brackets_stay_literal_with_markup_templates() {
    let mut app = started(
        "[todo.description]\nformat = \"[bold]{description}[/]\"\nhighlight_tags = \"red\"\n",
    );
    let screen = text(&scene(&mut app));
    assert!(screen.contains("Fix [x] in the [b]report[/b]"), "{screen}");
}

#[test]
fn links_are_highlighted() {
    let mut app = started("[todo.description]\nhighlight_links = \"primary\"\n");
    let work = app.store.children(Node::Workspace(app.store.root()))[0];
    add(
        &mut app.store,
        TodoParent::Workspace(work),
        "Read https://dooit.dev/docs now",
        |_| {},
    );
    let buffer = scene(&mut app);
    let screen = text(&buffer);
    let (y, line) = screen
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("https://"))
        .unwrap();
    let x = line[..line.find("https://").unwrap()].chars().count() as u16;
    let cell = &buffer[(x, y as u16)];
    assert_eq!(cell.fg, app.theme.primary);
    assert!(
        cell.modifier
            .contains(Modifier::UNDERLINED | Modifier::ITALIC)
    );
    let after = &buffer[(x + "https://dooit.dev/docs".len() as u16, y as u16)];
    assert!(!after.modifier.contains(Modifier::UNDERLINED));
}

#[test]
fn switching_themes_recolours_the_columns() {
    let mut app = started(&fixture("extras_config1.toml"));
    app.set_theme("dooit-gruvbox").unwrap();
    let switched = scene(&mut app);
    let mut fresh = started(&format!(
        "theme = \"dooit-gruvbox\"\n{}",
        fixture("extras_config1.toml")
    ));
    assert_eq!(switched, scene(&mut fresh));
}
