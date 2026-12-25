//! The bar from `[[bar]]`: every widget type, live updates, widths, and the
//! bars of dooit-extras configs 1, 2 and 3 written in TOML

mod common;

use std::time::Duration;

use chrono::TimeDelta;
use common::{app, now, press, render, style_dump, text};
use dooit::app::{App, Mode};
use dooit::bar::{PlatformInfo, WidgetKind};
use dooit::config;
use dooit::store::{Store, TodoParent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

/// Work (with Reports inside) holding a done, an overdue and an open todo
/// (plus a sub-todo), and an empty Home
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    store.add_workspace(Some(work), "Reports").unwrap();
    store.add_workspace(None, "Home").unwrap();
    let ws = TodoParent::Workspace(work);
    let done = store.add_todo(ws, "Send notes").unwrap();
    let mut todo = store.todo(done).unwrap().clone();
    todo.pending = false;
    store.save_todo(todo).unwrap();
    let late = store.add_todo(ws, "Pay rent").unwrap();
    let mut todo = store.todo(late).unwrap().clone();
    todo.due = Some(now() - TimeDelta::days(2));
    store.save_todo(todo).unwrap();
    store.add_todo(ws, "Plan trip").unwrap();
    store
        .add_todo(TodoParent::Todo(late), "Find the bill")
        .unwrap();
    store
}

/// Starts dooit with this `config.toml`, which must have no problems; the
/// platform widget shows Arch Linux wherever the tests run
fn started(toml: &str) -> App {
    let (config, mut problems) = config::load_str(toml, None);
    let mut app = app(sample());
    config::apply(&mut app, &config, &mut problems);
    assert!(problems.is_empty(), "{:?}", problems.messages);
    for widget in &mut app.bar {
        if let WidgetKind::Platform { info, .. } = &mut widget.kind {
            *info = PlatformInfo::named("Arch Linux");
        }
    }
    app
}

/// The bar's row on its own
fn bar(app: &mut App, width: u16) -> Buffer {
    let screen = render(app, width, 6);
    let mut row = Buffer::empty(Rect::new(0, 0, width, 1));
    for x in 0..width {
        row[(x, 0)] = screen[(x, 5)].clone();
    }
    row
}

/// The bar's text, without the spaces after the last widget
fn bar_text(app: &mut App, width: u16) -> String {
    text(&bar(app, width)).trim_end().to_string()
}

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn the_default_bar() {
    let mut app = started("");
    insta::assert_snapshot!(style_dump(&bar(&mut app, 60)));
}

#[test]
fn the_default_bar_counts_the_workspace_and_hints_at_help() {
    let mut app = started("");
    press(&mut app, &["j"]);
    let bar = bar_text(&mut app, 80);
    assert!(
        bar.starts_with(" NORMAL  \u{f14a} 1 \u{f0c8} 2 \u{f2d3} 1 "),
        "{bar}"
    );
    assert!(bar.ends_with(" ? help  10:30:00   tester"), "{bar}");
    // narrower, the spacers shrink first, then the widgets at the right end
    // are cut short or left out
    let start = " NORMAL  \u{f14a} 1 \u{f0c8} 2 \u{f2d3} 1 ";
    assert_eq!(bar_text(&mut app, 40), format!("{start} ? help  10:30:00"));
    assert_eq!(bar_text(&mut app, 34), format!("{start} ? help  10:3"));
    assert_eq!(bar_text(&mut app, 17), " NORMAL  \u{f14a} 1 \u{f0c8} 2");
}

#[test]
fn mode_user_workspace_text_clock_date_platform() {
    let mut app = started(
        r#"
[[bar]]
type = "mode"
modes = { normal = { label = "NOR" } }
[[bar]]
type = "user"
format = "[bold]{}[/]"
color = "green"
[[bar]]
type = "workspace"
[[bar]]
type = "text"
text = "[red]a[/]b"
format = "{}"
[[bar]]
type = "spacer"
[[bar]]
type = "platform"
[[bar]]
type = "date"
date_format = "%d %b"
[[bar]]
type = "clock"
time_format = "%H:%M"
bold = true
"#,
    );
    press(&mut app, &["j", "j"]);
    insta::assert_snapshot!(style_dump(&bar(&mut app, 70)));
}

#[test]
fn ticker_status_icons_progress_and_powerline() {
    let mut app = started(
        r#"
[[bar]]
type = "status_icons"
[[bar]]
type = "powerline"
glyph = "right_arrow"
color = "background3"
[[bar]]
type = "spacer"
[[bar]]
type = "powerline"
glyph = "left_rounded"
color = "primary"
[[bar]]
type = "ticker"
[[bar]]
type = "workspace_progress"
bg = "secondary"
[[bar]]
type = "powerline"
glyph = "left_flame"
[[bar]]
type = "powerline"
glyph = "right_ice"
"#,
    );
    press(&mut app, &["j"]);
    insta::assert_snapshot!(style_dump(&bar(&mut app, 60)));
}

#[test]
fn every_powerline_glyph() {
    let mut toml = String::new();
    for name in <dooit::bar::Glyph as strum::VariantNames>::VARIANTS {
        toml.push_str(&format!(
            "[[bar]]\ntype = \"powerline\"\nglyph = \"{name}\"\n"
        ));
    }
    let mut app = started(&toml);
    assert_eq!(
        bar_text(&mut app, 20),
        "\u{e0b8}\u{e0ba}\u{e0bc}\u{e0be}\u{e0b0}\u{e0b2}\u{e0b4}\u{e0b6}\u{e0ca} \u{e0c8}\u{e0c2} \u{e0c0}"
    );
}

#[test]
fn widgets_follow_the_data() {
    let mut app = started(
        "[[bar]]\ntype = \"mode\"\n[[bar]]\ntype = \"workspace\"\nno_workspace_text = \"none\"\n\
         [[bar]]\ntype = \"workspace_progress\"\n[[bar]]\ntype = \"status_icons\"\n\
         completed_icon = \"c\"\npending_icon = \"p\"\noverdue_icon = \"o\"\n",
    );
    assert_eq!(bar_text(&mut app, 50), " NORMAL  none");

    press(&mut app, &["j"]);
    assert_eq!(bar_text(&mut app, 50), " NORMAL  Work  33%  c1 p2 o1");

    // completing the open todo: Plan trip is the third
    press(&mut app, &["tab", "j", "j", "j", "c"]);
    assert_eq!(bar_text(&mut app, 50), " NORMAL  Work  66%  c2 p1 o1");

    press(&mut app, &["i"]);
    assert_eq!(app.mode, Mode::Insert);
    assert!(bar_text(&mut app, 50).starts_with(" INSERT "));
    press(&mut app, &["escape", "tab"]);

    // a nested workspace, with no todos
    press(&mut app, &["z", "j"]);
    assert_eq!(
        bar_text(&mut app, 50),
        " NORMAL  Work/Reports  0%  c0 p0 o0"
    );
}

#[test]
fn the_clock_and_date_follow_the_time() {
    let mut app = started("[[bar]]\ntype = \"date\"\n[[bar]]\ntype = \"clock\"\n");
    assert_eq!(bar_text(&mut app, 30), " Dec 25  10:30:00");
    app.fixed_now = Some(now() + TimeDelta::hours(14) + TimeDelta::seconds(5));
    assert_eq!(bar_text(&mut app, 30), " Dec 26  00:30:05");
}

#[test]
fn the_ticker_counts_pauses_and_resets() {
    let mut app = started("[[bar]]\ntype = \"ticker\"\npaused_text = \"[yellow]Paused[/]\"\n");
    let at =
        |app: &mut App, seconds: i64| app.fixed_now = Some(now() + TimeDelta::seconds(seconds));
    assert_eq!(bar_text(&mut app, 20), " No Timers");
    assert_eq!(app.next_wake(), None);

    press(&mut app, &["s"]);
    assert_eq!(bar_text(&mut app, 20), " 0s");
    at(&mut app, 65);
    assert_eq!(bar_text(&mut app, 20), " 1m 5s");
    app.fixed_now = Some(now() + TimeDelta::milliseconds(65_300));
    assert_eq!(app.next_wake(), Some(Duration::from_millis(700)));

    at(&mut app, 70);
    press(&mut app, &["S"]);
    assert_eq!(bar_text(&mut app, 20), " Paused");
    assert_eq!(app.next_wake(), None);

    // the pause isn't counted
    at(&mut app, 100);
    press(&mut app, &["s"]);
    at(&mut app, 3700);
    assert_eq!(bar_text(&mut app, 20), " 1h 1m 10s");

    press(&mut app, &["S", "S"]);
    assert_eq!(bar_text(&mut app, 20), " No Timers");
}

#[test]
fn the_ticker_keys_show_in_help() {
    let mut app = started("[[bar]]\ntype = \"ticker\"\nresume_key = \"<ctrl+t>\"\n");
    let groups = app.help_groups();
    let rows: Vec<(&str, &str)> = groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .map(|r| (r.keys.as_str(), r.description.as_str()))
        .collect();
    assert!(rows.contains(&(
        "<ctrl+t>",
        "Start the ticker's stopwatch, or carry on after a pause"
    )));
    assert!(rows.contains(&("S", "Pause the ticker's stopwatch, or reset it when paused")));
    press(&mut app, &["ctrl+t"]);
    assert_eq!(bar_text(&mut app, 20), " 0s");
}

#[test]
fn widths_fit_fix_and_fill() {
    let mut app = started(
        "[[bar]]\ntype = \"text\"\ntext = \"ab\"\nwidth = 6\nbg = \"red\"\n\
         [[bar]]\ntype = \"spacer\"\nbg = \"green\"\n\
         [[bar]]\ntype = \"workspace\"\n\
         [[bar]]\ntype = \"user\"\nwidth = 4\n\
         [[bar]]\ntype = \"spacer\"\nwidth = 3\n",
    );
    // the workspace widget has no text, so it's left out; the user name is
    // cut short; the fixed text is coloured only as far as its text
    insta::assert_snapshot!(style_dump(&bar(&mut app, 24)));
}

#[test]
fn without_a_fill_the_rest_of_the_bar_stays_plain() {
    let mut app = started("[[bar]]\ntype = \"user\"\n");
    let row = bar(&mut app, 20);
    assert_eq!(text(&row), " tester             ");
    assert_eq!(row[(10, 0)].bg, app.theme.background2);
}

#[test]
fn switching_themes_recolours_the_bar() {
    let toml = fixture("extras_config3.toml");
    let mut app = started(&toml);
    app.set_theme("dooit-gruvbox").unwrap();
    let mut fresh =
        started(&toml.replace("theme = \"dooit-everforest\"", "theme = \"dooit-gruvbox\""));
    assert_eq!(bar(&mut app, 80), bar(&mut fresh, 80));
}

/// Config 1's weather is a command widget (`echo -4°C`): Unix only, since
/// `cmd` prints `°` in the console's code page
#[cfg(unix)]
#[test]
fn extras_config_1_bar() {
    let mut app = started(&fixture("extras_config1.toml"));
    press(&mut app, &["j"]);
    // the first tick starts the weather command
    app.tick();
    app.wait_for_commands(Duration::from_secs(5));
    insta::assert_snapshot!(style_dump(&bar(&mut app, 80)));
}

#[test]
fn extras_config_2_bar() {
    let mut app = started(&fixture("extras_config2.toml"));
    press(&mut app, &["j"]);
    insta::assert_snapshot!(style_dump(&bar(&mut app, 80)));
    press(&mut app, &["i"]);
    insta::assert_snapshot!("extras_config_2_bar_insert", style_dump(&bar(&mut app, 80)));
}

#[test]
fn extras_config_3_bar() {
    let mut app = started(&fixture("extras_config3.toml"));
    insta::assert_snapshot!(style_dump(&bar(&mut app, 80)));
    press(&mut app, &["s"]);
    app.fixed_now = Some(now() + TimeDelta::seconds(75));
    insta::assert_snapshot!(
        "extras_config_3_bar_ticking",
        style_dump(&bar(&mut app, 80))
    );
}
