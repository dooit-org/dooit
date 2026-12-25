//! `[dashboard]`, `[appearance]` and `toggle_workspaces`: dooit-extras'
//! dashboards (configs 1–3), `dim_unfocused`, `custom_tree_borders` and
//! `toggle_workspaces` written in TOML

mod common;

use chrono::NaiveDateTime;
use common::{app, press, render, style_dump, text};
use dooit::app::{App, Focus};
use dooit::config;
use dooit::store::{Store, Todo, TodoField, TodoParent};

fn at(value: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").unwrap()
}

fn add(store: &mut Store, parent: TodoParent, description: &str, edit: impl FnOnce(&mut Todo)) {
    let id = store.add_todo(parent, description).unwrap();
    let mut todo = store.todo(id).unwrap().clone();
    edit(&mut todo);
    store.save_todo(todo).unwrap();
}

/// Two workspaces; todos due later today, overdue since this morning, overdue
/// since yesterday (nested), completed, and with no date. The clock is
/// 2026-12-25 10:30.
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    let home = store.add_workspace(None, "Home").unwrap();
    let ws = TodoParent::Workspace(work);
    add(&mut store, ws, "Write the report", |t| {
        t.due = Some(at("2026-12-25 18:00"))
    });
    add(&mut store, ws, "Call Bob", |t| {
        t.due = Some(at("2026-12-25 08:00"))
    });
    add(&mut store, ws, "Done already", |t| {
        t.due = Some(at("2026-12-25 09:00"));
        t.pending = false;
    });
    add(&mut store, ws, "Someday", |_| {});
    let parent = store.workspace_todos(work)[0];
    add(
        &mut store,
        TodoParent::Todo(parent),
        "Gather numbers",
        |t| t.due = Some(at("2026-12-24 12:00")),
    );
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

fn problems(toml: &str) -> Vec<String> {
    config::load_str(toml, None).1.messages
}

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap()
}

// ------------- dashboard -------------

#[test]
fn extras_config_1_dashboard() {
    let mut app = started(&fixture("extras_config1.toml"));
    insta::assert_snapshot!(style_dump(&render(&mut app, 100, 26)));
}

#[test]
fn extras_config_2_dashboard() {
    let mut app = started(&fixture("extras_config2.toml"));
    let buffer = render(&mut app, 100, 28);
    let screen = text(&buffer);
    // due today and pending: later today and this morning's; overdue: this
    // morning's and yesterday's
    assert!(screen.contains("Tasks pending today: 2"), "{screen}");
    assert!(screen.contains("Tasks still overdue: 2"), "{screen}");
    insta::assert_snapshot!(style_dump(&buffer));
}

#[test]
fn extras_config_3_dashboard() {
    let mut app = started(&fixture("extras_config3.toml"));
    insta::assert_snapshot!(style_dump(&render(&mut app, 100, 26)));
}

#[test]
fn placeholders_refresh_every_time_the_dashboard_shows() {
    let mut app = started(
        "[dashboard]\nlines = [\"{due_today} {overdue} {pending} {completed} {total} {date} {{x}}\"]\n",
    );
    let line = |app: &mut App| {
        let screen = text(&render(app, 80, 8));
        screen.lines().nth(3).unwrap().to_string()
    };
    assert!(line(&mut app).contains("2 2 5 1 6 Friday, 25 Dec {x}"));

    // completing "Write the report" completes its overdue sub-todo too
    let work = app.store.child_workspaces(app.store.root())[0];
    let report = app.store.workspace_todos(work)[0];
    app.set_todo_field(report, TodoField::Pending(false))
        .unwrap();
    assert!(line(&mut app).contains("1 1 3 3 6 Friday, 25 Dec {x}"));

    // and the date follows the clock
    app.fixed_now = Some(at("2026-12-26 09:00"));
    assert!(line(&mut app).contains("0 1 3 3 6 Saturday, 26 Dec {x}"));
}

#[test]
fn lines_wrap_and_centre_like_python_in_a_narrow_pane() {
    // checked cell by cell against the Python version at these widths
    let mut app = started("");
    insta::assert_snapshot!(text(&render(&mut app, 40, 12)));
    insta::assert_snapshot!("dashboard_25_columns", text(&render(&mut app, 25, 12)));
}

const ART: &str = r#"[dashboard]
align = "ALIGN"
lines = ["[bold]A title[/]", '''
 /\_/\
( o.o )  [red]meow[/]
 > ^ <''', "", "[green]{pending} to go[/]"]
"#;

#[test]
fn align_places_each_block_and_art_keeps_its_shape() {
    for align in ["left", "center", "right"] {
        let mut app = started(&ART.replace("ALIGN", align));
        insta::assert_snapshot!(format!("align_{align}"), text(&render(&mut app, 50, 12)));
    }
}

#[test]
fn art_wider_than_the_pane_is_cut_not_wrapped() {
    let mut app = started(&ART.replace("ALIGN", "center"));
    insta::assert_snapshot!(text(&render(&mut app, 18, 12)));
}

#[test]
fn dashboard_mistakes_are_reported_and_the_lines_kept() {
    let toml = "[dashboard]\nlines = [\n  \"{due_tody} left\",\n  \"[gren]x[/]\",\n]\n";
    assert_eq!(
        problems(toml),
        [
            "dashboard.lines[1] (line 3): unknown placeholder '{due_tody}', did you mean \
             '{due_today}'? (write {{ for a literal {)",
            "dashboard.lines[2] (line 4): '[gren]': unknown color or style 'gren', did you \
             mean 'green'?",
        ]
    );
    let (config, _) = config::load_str(toml, None);
    assert_eq!(config.dashboard.lines, ["{due_tody} left", "[gren]x[/]"]);
    // a line that isn't text: the default lines
    let toml = "[dashboard]\nlines = [\"a\", 3]\n";
    assert_eq!(
        problems(toml),
        ["dashboard.lines[2] (line 2): invalid type: integer `3`, expected a string"]
    );
    let (config, _) = config::load_str(toml, None);
    assert_eq!(config.dashboard.lines, config::defaults().dashboard.lines);
    assert_eq!(
        problems("[dashboard]\nalign = \"centre\"\n"),
        [
            "dashboard.align (line 2): unknown variant `centre`, expected one of `left`, `center`, `right`"
        ]
    );
    assert_eq!(
        problems("[dashboard]\ndate_format = \"%Q\"\n"),
        ["dashboard.date_format (line 2): expected a strftime pattern like '%Y-%m-%d', got '%Q'"]
    );
}

// ------------- appearance -------------

#[test]
fn the_unfocused_pane_fades() {
    // checked cell by cell against the Python version (opacity 50 and 60)
    let mut app = started("[appearance]\nunfocused_opacity = 50\n");
    press(&mut app, &["j"]);
    insta::assert_snapshot!("faded_todos", style_dump(&render(&mut app, 60, 10)));
    press(&mut app, &["tab", "j"]);
    insta::assert_snapshot!("faded_workspaces", style_dump(&render(&mut app, 60, 10)));
}

#[test]
fn an_opacity_of_100_changes_nothing() {
    let mut faded = started("[appearance]\nunfocused_opacity = 100\n");
    let mut plain = app(sample());
    press(&mut faded, &["j"]);
    press(&mut plain, &["j"]);
    assert_eq!(render(&mut faded, 60, 10), render(&mut plain, 60, 10));
}

#[test]
fn border_styles() {
    let mut app = started(
        "[appearance]\nborder = \"rounded\"\nfocused_border = \"double\"\nunfocused_opacity = 40\n",
    );
    // the dashboard takes `border`
    insta::assert_snapshot!("rounded_dashboard", style_dump(&render(&mut app, 60, 8)));
    press(&mut app, &["j"]);
    insta::assert_snapshot!(
        "double_focused_rounded_faded",
        style_dump(&render(&mut app, 60, 8))
    );
}

#[test]
fn every_border_kind_draws() {
    let mut screens = String::new();
    let kinds = [
        "plain",
        "rounded",
        "double",
        "thick",
        "heavy",
        "dashed",
        "quadrant_inside",
        "quadrant_outside",
        "blank",
        "hidden",
        "none",
    ];
    for kind in kinds {
        let mut app = started(&format!(
            "[appearance]\nborder = \"{kind}\"\nfocused_border = \"{kind}\"\n"
        ));
        press(&mut app, &["j"]);
        screens.push_str(&format!("{kind}:\n{}\n\n", text(&render(&mut app, 40, 7))));
    }
    insta::assert_snapshot!(screens);
}

#[test]
fn appearance_mistakes_are_reported() {
    assert_eq!(
        problems("[appearance]\nborder = \"round\"\nunfocused_opacity = 0\n"),
        [
            "appearance.border (line 2): unknown variant `round`, expected one of `plain`, \
             `rounded`, `double`, `heavy`, `thick`, `dashed`, `quadrant_inside`, \
             `quadrant_outside`, `blank`, `hidden`, `none`",
            "appearance.unfocused_opacity (line 3): expected a number from 1 to 100, got 0",
        ]
    );
}

// ------------- toggle_workspaces -------------

const TOGGLE: &str = "[keys]\n\"<ctrl+b>\" = \"toggle_workspaces\"\n";

#[test]
fn toggling_hides_the_workspaces_and_focuses_the_todos() {
    let mut app = started(TOGGLE);
    press(&mut app, &["j", "ctrl+b"]);
    assert!(app.workspaces_hidden);
    assert_eq!(app.focus, Focus::Todos);
    // keys act on the todos, and tab doesn't focus the hidden pane
    press(&mut app, &["j", "tab", "j"]);
    assert_eq!(app.focus, Focus::Todos);
    insta::assert_snapshot!(style_dump(&render(&mut app, 60, 9)));

    press(&mut app, &["ctrl+b"]);
    assert!(!app.workspaces_hidden);
    assert_eq!(app.focus, Focus::Workspaces);
    assert!(text(&render(&mut app, 60, 9)).contains("Works…"));
}

#[test]
fn toggling_with_no_workspace_highlighted_keeps_the_dashboard_full_width() {
    let mut app = started(TOGGLE);
    press(&mut app, &["ctrl+b"]);
    assert!(app.workspaces_hidden);
    assert_eq!(app.focus, Focus::Workspaces);
    insta::assert_snapshot!(text(&render(&mut app, 50, 8)));

    // the hidden tree still moves: a workspace's todos show, full width
    press(&mut app, &["j"]);
    assert!(text(&render(&mut app, 50, 8)).contains("Write the report"));
    press(&mut app, &["tab"]);
    assert_eq!(app.focus, Focus::Todos);
    press(&mut app, &["ctrl+b"]);
    assert_eq!(app.focus, Focus::Workspaces);
}

#[test]
fn toggle_workspaces_is_in_the_help_screen_when_bound() {
    let app = started(TOGGLE);
    let rows: Vec<_> = app.help_groups().into_iter().flat_map(|g| g.rows).collect();
    assert!(
        rows.iter()
            .any(|r| r.description.starts_with("Hide or show the workspace"))
    );
}
