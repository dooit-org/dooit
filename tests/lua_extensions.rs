//! `config.lua`'s bar widgets (`dooit.widget`), column formatters
//! (`dooit.formatter`), dashboard (`dooit.dashboard`) and styled text
//! (`dooit.styled`, `dooit.markup`), driven against an in-memory database.
//! Includes dooit-extras' `Custom` widget uses (a polled value, an
//! event-driven one) and config 2's dashboard written in Lua.

mod common;

use std::time::Duration;

use chrono::{NaiveDateTime, TimeDelta};
use common::{app, now, press, render, text};
use dooit::app::{App, BarOverlay};
use dooit::config;
use dooit::lua::{self, LuaSource};
use dooit::notify::{Level, Notice};
use dooit::store::{Store, TodoParent};
use ratatui::buffer::Buffer;

fn at(value: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").unwrap()
}

/// Work holding "a" (due 2026-12-31) and "b" (with child "b1"), then Home
/// holding "milk"
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    let a = store.add_todo(TodoParent::Workspace(work), "a").unwrap();
    let mut todo = store.todo(a).unwrap().clone();
    todo.due = Some(at("2026-12-31 00:00"));
    store.save_todo(todo).unwrap();
    let b = store.add_todo(TodoParent::Workspace(work), "b").unwrap();
    store.add_todo(TodoParent::Todo(b), "b1").unwrap();
    let home = store.add_workspace(None, "Home").unwrap();
    store.add_todo(TodoParent::Workspace(home), "milk").unwrap();
    store
}

/// An app with `toml` and `lua` loaded the way dooit starts, and the
/// startup notice
fn load_with(store: Store, toml: &str, lua: &str) -> (App, Option<Notice>) {
    let (config, mut problems) = config::load_str(toml, None);
    let mut app = app(store);
    let source = LuaSource::new("config.lua", lua);
    let lua_problems = config::apply_with_lua(&mut app, &config, &mut problems, Some(&source));
    let toml_problems = problems.notice().map_or_else(Vec::new, |n| n.messages);
    let notice =
        lua::startup_notice(&[("config.toml", toml_problems), ("config.lua", lua_problems)]);
    app.start();
    (app, notice)
}

fn load(toml: &str, lua: &str) -> (App, Option<Notice>) {
    load_with(sample(), toml, lua)
}

fn started(toml: &str, lua: &str) -> App {
    let (app, notice) = load(toml, lua);
    assert_eq!(notice, None);
    app
}

/// The problems of loading this `config.lua` (and `config.toml`)
fn problems(toml: &str, lua: &str) -> Vec<String> {
    load(toml, lua).1.map_or_else(Vec::new, |n| n.messages)
}

fn eval(app: &mut App, code: &str) -> String {
    lua::eval(app, code).unwrap_or_else(|e| panic!("{code}: {e}"))
}

/// The notification on show, taken away so the next one can be told apart
fn take_notification(app: &mut App) -> Option<(Level, String)> {
    match app.overlay.take() {
        Some(BarOverlay::Notification(n)) => Some((n.level, n.message.to_string())),
        other => {
            app.overlay = other;
            None
        }
    }
}

const WIDTH: u16 = 100;
const HEIGHT: u16 = 10;

fn screen(app: &mut App) -> Buffer {
    render(app, WIDTH, HEIGHT)
}

/// The bar's text, trailing spaces trimmed
fn bar_text(app: &mut App) -> String {
    let buffer = screen(app);
    let text = text(&buffer);
    text.lines().last().unwrap().trim_end().to_string()
}

/// The screen line holding `needle`
fn line_with(buffer: &Buffer, needle: &str) -> String {
    let screen = text(buffer);
    let found = screen.lines().find(|l| l.contains(needle));
    found
        .unwrap_or_else(|| panic!("no '{needle}' in\n{screen}"))
        .to_string()
}

/// The first cell showing `needle` (its first character)
fn cell_of(buffer: &Buffer, needle: &str) -> (u16, u16) {
    let screen = text(buffer);
    for (y, line) in screen.lines().enumerate() {
        if let Some(byte) = line.find(needle) {
            let x = line[..byte].chars().count();
            return (x as u16, y as u16);
        }
    }
    panic!("no '{needle}' in\n{screen}");
}

/// Highlights Work's todo "a" (the todo pane has focus)
fn select_a(app: &mut App) {
    press(app, &["j", "tab", "j"]);
}

fn tick_at(app: &mut App, secs: i64) {
    app.fixed_now = Some(now() + TimeDelta::seconds(secs));
    app.tick();
}

// ---------------- widgets ----------------

#[test]
fn a_lua_widget_takes_every_common_bar_setting_and_its_own() {
    let toml = r#"
[[bar]]
type = "greeting"
who = "world"
format = "<{}>"
color = "red"
bg = "green"
bold = true
width = 16

[[bar]]
type = "greeting"
"#;
    let lua = "dooit.widget('greeting', function(opts) return 'hi ' .. (opts.who or 'you') end)";
    let mut app = started(toml, lua);
    let buffer = screen(&mut app);
    let bar = line_with(&buffer, "<hi world>");
    assert_eq!(bar.trim_end(), "<hi world>       hi you");

    let theme = &app.theme;
    let cell = &buffer[cell_of(&buffer, "<hi")];
    assert_eq!(cell.fg, theme.red);
    assert_eq!(cell.bg, theme.green);
    assert!(cell.modifier.contains(ratatui::style::Modifier::BOLD));
}

#[test]
fn a_lua_widget_gets_its_options_as_plain_lua_values() {
    let toml = r#"
[[bar]]
type = "probe"
day = 2026-12-31
list = [1, "a"]
nested = { n = 2.5 }
"#;
    let lua = "dooit.widget('probe', function(o) \
               return o.day .. ' ' .. #o.list .. o.list[2] .. ' ' .. o.nested.n \
               .. ' ' .. tostring(getmetatable(o.list)) end)";
    let mut app = started(toml, lua);
    let buffer = screen(&mut app);
    line_with(&buffer, "2026-12-31 2a 2.5 nil");
}

#[test]
fn a_polled_widget_runs_at_startup_then_every_interval() {
    // dooit-extras' Custom(api, function=..., interval=5)
    let lua = "n = 0
               dooit.widget('polled', function() n = n + 1; return 'polled ' .. n end, {every = 5})";
    let mut app = started("[[bar]]\ntype = \"polled\"\n", lua);
    assert_eq!(bar_text(&mut app), " polled 1");
    assert!(app.next_wake().unwrap() <= Duration::from_secs(5));

    tick_at(&mut app, 4);
    // keys don't run it
    press(&mut app, &["j"]);
    assert_eq!(bar_text(&mut app), " polled 1");
    tick_at(&mut app, 5);
    assert_eq!(bar_text(&mut app), " polled 2");
    // fell behind: runs once
    tick_at(&mut app, 30);
    tick_at(&mut app, 31);
    assert_eq!(bar_text(&mut app), " polled 3");
    // drawing doesn't run it
    screen(&mut app);
    assert_eq!(eval(&mut app, "n"), "3");
}

#[test]
fn an_event_driven_widget_runs_on_its_events_only() {
    // dooit-extras' Custom, refreshed on TODO_STATUS_CHANGED instead of a timer
    let lua = "runs = 0
               dooit.widget('done', function()
                 runs = runs + 1
                 return #dooit.todos{status = 'completed'} .. ' done'
               end, {on = {'todo_status_changed'}})";
    let mut app = started("[[bar]]\ntype = \"done\"\n", lua);
    assert_eq!(bar_text(&mut app), " 0 done");

    select_a(&mut app);
    assert_eq!(eval(&mut app, "runs"), "1");
    press(&mut app, &["c"]);
    assert_eq!(bar_text(&mut app), " 1 done");
    // completing b completes b1 too: two events in one go, one run
    press(&mut app, &["j", "c"]);
    assert_eq!(bar_text(&mut app), " 3 done");
    assert_eq!(eval(&mut app, "runs"), "3");
    // a change made from Lua counts too
    eval(&mut app, "dooit.current_todo():toggle_complete()");
    assert_eq!(bar_text(&mut app), " 1 done");
}

#[test]
fn a_widget_with_neither_events_nor_interval_runs_after_every_key() {
    let lua = "dooit.widget('where', function()
                 local todo = dooit.current_todo()
                 return dooit.mode() .. ' ' .. (todo and todo.description or '-')
               end)";
    let mut app = started("[[bar]]\ntype = \"where\"\n", lua);
    assert_eq!(bar_text(&mut app), " NORMAL -");
    select_a(&mut app);
    assert_eq!(bar_text(&mut app), " NORMAL a");
    press(&mut app, &["i"]);
    assert_eq!(bar_text(&mut app), " INSERT a");
}

#[test]
fn widget_text_can_be_styled_and_nil_hides_the_widget() {
    let toml = "[[bar]]\ntype = \"status\"\n[[bar]]\ntype = \"text\"\ntext = \"|\"\n";
    let lua = "show = true
               dooit.widget('status', function()
                 if not show then return nil end
                 return {'[x] ', dooit.styled('ok', {color = 'primary', bold = true})}
               end)";
    let mut app = started(toml, lua);
    let buffer = screen(&mut app);
    // strings are literal: the brackets stay
    assert_eq!(line_with(&buffer, "|").trim_end(), " [x] ok  |");
    let ok = &buffer[cell_of(&buffer, "ok")];
    assert_eq!(ok.fg, app.theme.primary);

    // colours are theme names, looked up when drawn
    app.run_action("set_theme", &["dooit-gruvbox".into()])
        .unwrap();
    let buffer = screen(&mut app);
    assert_eq!(buffer[cell_of(&buffer, "ok")].fg, app.theme.primary);
    assert_ne!(app.theme.primary, dooit::theme::Theme::nord().primary);

    eval(&mut app, "show = false");
    press(&mut app, &["j"]);
    assert_eq!(bar_text(&mut app), " |");
}

#[test]
fn a_failing_widget_shows_nothing_and_is_notified_once_per_error() {
    let lua = "mode = 'error'
               dooit.widget('flaky', function()
                 if mode == 'error' then error('no network') end
                 if mode == 'bad' then return true end
                 return 'fine'
               end, {every = 1})";
    let (mut app, notice) = load("[[bar]]\ntype = \"flaky\"\n", lua);
    assert_eq!(notice, None);
    let failed = "the flaky widget failed: config.lua:3: no network";
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Error, failed.into()))
    );
    assert_eq!(bar_text(&mut app), "");
    tick_at(&mut app, 1);
    assert_eq!(take_notification(&mut app), None);

    eval(&mut app, "mode = 'bad'");
    tick_at(&mut app, 2);
    assert_eq!(
        take_notification(&mut app),
        Some((
            Level::Error,
            "the flaky widget failed: expected text, styled text or a list of them, got boolean"
                .into()
        ))
    );
    eval(&mut app, "mode = 'fine'");
    tick_at(&mut app, 3);
    assert_eq!(bar_text(&mut app), " fine");
    // working again in between: the same error is news again
    eval(&mut app, "mode = 'error'");
    tick_at(&mut app, 4);
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Error, failed.into()))
    );
}

#[test]
fn widget_names_and_options_are_checked() {
    assert_eq!(
        problems("", "dooit.widget('clock', function() end)"),
        ["config.lua:1: 'clock' is a built-in widget type; pick another name"]
    );
    assert_eq!(
        problems(
            "",
            "dooit.widget('w', function() end, {on = {'todo_status_change'}})"
        ),
        [
            "config.lua:1: on: unknown event 'todo_status_change', did you mean 'todo_status_changed'?"
        ]
    );
    assert_eq!(
        problems("", "dooit.widget('w', function() end, {every = 0.01})"),
        ["config.lua:1: every needs at least 0.1 seconds, got 0.01"]
    );
    assert_eq!(
        problems("", "dooit.widget('w', function() end, {evry = 5})"),
        ["config.lua:1: unknown field `evry`, expected `on` or `every`"]
    );
    assert_eq!(
        problems("", "dooit.widget('w', function() end, {on = 'startup'})"),
        ["config.lua:1: on: invalid type: string, expected table"]
    );
}

#[test]
fn bar_types_include_the_lua_widgets() {
    let toml = "[[bar]]\ntype = \"weathr\"\n";
    let lua = "dooit.widget('weather', function() return '-4°C' end)";
    assert_eq!(
        problems(toml, lua),
        ["bar[1].type (line 2): unknown value 'weathr', did you mean 'weather'?"]
    );
    // without config.lua the type is unknown
    let messages = problems("[[bar]]\ntype = \"weather\"\n", "");
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].starts_with("bar[1].type (line 2): unknown value 'weather'"),
        "{messages:?}"
    );
}

#[test]
fn redefining_a_widget_replaces_it() {
    let lua = "dooit.widget('w', function() return 'old' end)
               dooit.widget('w', function() return 'new' end)";
    let mut app = started("[[bar]]\ntype = \"w\"\n", lua);
    assert_eq!(bar_text(&mut app), " new");
}

// ---------------- formatters ----------------

#[test]
fn a_formatter_falls_through_to_the_toml_formatting_on_nil() {
    let lua = "dooit.formatter('todo.due', function(due, todo)
                 if due then return 'due ' .. due:sub(6, 10) end
               end)
               dooit.formatter('todo.status', function(status, todo)
                 if todo.description == 'b' then return status:upper() end
               end)";
    let mut app = started("", lua);
    select_a(&mut app);
    let buffer = screen(&mut app);
    assert!(line_with(&buffer, " a ").contains("due 12-31"));
    // no due date: nil, so the TOML placeholder
    let b = line_with(&buffer, " b ");
    assert!(b.contains("PENDING"), "{b}");
    assert!(!b.contains("due"), "{b}");
    // "a" falls through to the TOML status icon
    let a = line_with(&buffer, " a ");
    assert!(!a.contains("PENDING"), "{a}");
}

#[test]
fn formatters_return_literal_or_styled_text() {
    let lua = "dooit.formatter('todo.description', function(text, todo)
                 if todo.is_pending then
                   return dooit.styled('[' .. text .. ']', {color = 'red', strike = true})
                 end
                 return dooit.markup('[green]done:[/] ') .. text
               end)";
    let mut app = started("[todo.description]\nstrike_completed = true\n", lua);
    select_a(&mut app);
    press(&mut app, &["j", "c"]);
    let buffer = screen(&mut app);
    let a = &buffer[cell_of(&buffer, "[a]")];
    assert_eq!(a.fg, app.theme.red);
    assert!(a.modifier.contains(ratatui::style::Modifier::CROSSED_OUT));
    let done = &buffer[cell_of(&buffer, "done: b")];
    assert_eq!(done.fg, app.theme.green);
    // the whole cell is the formatter's: no TOML strike on completed todos
    let (x, y) = cell_of(&buffer, "done: b");
    let b = &buffer[(x + 6, y)];
    assert_eq!(b.symbol(), "b");
    assert!(!b.modifier.contains(ratatui::style::Modifier::CROSSED_OUT));
}

#[test]
fn the_workspace_description_formatter_gets_the_workspace() {
    let lua = "dooit.formatter('workspace.description', function(text, ws)
                 return text .. ' (' .. #ws.todos .. ')'
               end)";
    let mut app = started("", lua);
    let buffer = screen(&mut app);
    assert!(line_with(&buffer, "Work (2)").contains("Work (2)"));
    assert!(line_with(&buffer, "Home (1)").contains("Home (1)"));
}

#[test]
fn formatter_keys_are_checked() {
    assert_eq!(
        problems("", "dooit.formatter('todo.dew', function() end)"),
        ["config.lua:1: unknown formatter 'todo.dew', did you mean 'todo.due'?"]
    );
}

#[test]
fn a_failing_formatter_falls_back_and_is_notified_once() {
    let lua = "dooit.formatter('todo.due', function(due) error('boom') end)";
    let mut app = started("[todo.due]\ncasual = false\nrelative = false", lua);
    select_a(&mut app);
    let buffer = screen(&mut app);
    // the TOML due date
    assert!(line_with(&buffer, " a ").contains("2026-12-31"));
    app.tick();
    assert_eq!(
        take_notification(&mut app),
        Some((
            Level::Error,
            "the todo.due formatter failed: config.lua:1: boom".into()
        ))
    );
    screen(&mut app);
    app.tick();
    assert_eq!(take_notification(&mut app), None);
}

#[test]
fn formatters_and_the_dashboard_cant_change_items() {
    let lua = "dooit.formatter('todo.description', function(text, todo)
                 todo:toggle_complete()
               end)";
    let mut app = started("", lua);
    select_a(&mut app);
    screen(&mut app);
    app.tick();
    let (level, message) = take_notification(&mut app).unwrap();
    assert_eq!(level, Level::Error);
    assert!(
        message.ends_with("config.lua:2: items can't be changed from here"),
        "{message}"
    );
    assert!(app.store.todos().all(|t| t.pending));
}

#[test]
fn a_formatter_that_takes_too_long_is_stopped_and_dropped() {
    let lua = "calls = 0
               dooit.formatter('todo.due', function() calls = calls + 1; while true do end end)";
    let mut app = started("[todo.due]\ncasual = false\nrelative = false", lua);
    dooit::lua::set_time_limit(app.lua.as_ref().unwrap(), Duration::from_millis(50));
    select_a(&mut app);
    let buffer = screen(&mut app);
    assert!(line_with(&buffer, " a ").contains("2026-12-31"));
    app.tick();
    assert_eq!(
        take_notification(&mut app),
        Some((
            Level::Error,
            "the todo.due formatter in config.lua took too long, so dooit stopped using it".into()
        ))
    );
    screen(&mut app);
    assert_eq!(eval(&mut app, "calls"), "1");
}

#[test]
fn formatters_size_their_columns() {
    let lua = "dooit.formatter('todo.urgency', function(u, todo)
                 if todo.description == 'a' then return 'very urgent' end
               end)";
    let mut app = started("", lua);
    select_a(&mut app);
    let buffer = screen(&mut app);
    let a = line_with(&buffer, " a ");
    assert!(a.contains("very urgent"), "{a}");
}

// ---------------- dashboard ----------------

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap()
}

/// dooit-extras config 2's `setup_dashboard`, in Lua
const CONFIG_2_DASHBOARD: &str = r#"
dooit.dashboard(function(counts)
  local cat = dooit.markup([=[
[primary]
   ,-.       _,---._ __  / \
 /  )    .-'       `./ /   \
(  (   ,'            `/    /|
 \  `-"             \'\   / |
  `.              ,  \ \ /  |
   /`.          ,'-`----Y   |
  (            ;        |   '
  |  ,-.    ,-'         |  /
  |  | (   |      [red]TODOS[/red] | /
  )  |  \  `.___________|/
  `--'   `--'
    [/]]=])
  return {
    dooit.styled(
      "Another day, another opportunity to organize my todos and then procrastinate",
      {color = "secondary", bold = true, italic = true}
    ),
    cat,
    "",
    "",
    dooit.styled("\u{f0820} Tasks pending today: " .. counts.due_today, {color = "green"}),
    dooit.styled("\u{f0047} Tasks still overdue: " .. counts.overdue, {color = "red"}),
  }
end)
"#;

/// Todos due later today, overdue since this morning, and overdue since
/// yesterday
fn dashboard_sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    for (name, due) in [
        ("Write the report", "2026-12-25 18:00"),
        ("Call Bob", "2026-12-25 08:00"),
        ("Gather numbers", "2026-12-24 12:00"),
    ] {
        let id = store.add_todo(TodoParent::Workspace(work), name).unwrap();
        let mut todo = store.todo(id).unwrap().clone();
        todo.due = Some(at(due));
        store.save_todo(todo).unwrap();
    }
    store
}

#[test]
fn extras_config_2_dashboard_written_in_lua() {
    let toml = fixture("extras_config2.toml");
    let (mut in_toml, notice) = load_with(dashboard_sample(), &toml, "");
    assert_eq!(notice, None);
    let (mut in_lua, notice) = load_with(dashboard_sample(), &toml, CONFIG_2_DASHBOARD);
    assert_eq!(notice, None);
    let expected = render(&mut in_toml, 100, 28);
    let buffer = render(&mut in_lua, 100, 28);
    assert_eq!(text(&buffer), text(&expected));
    assert_eq!(buffer, expected);
    assert!(text(&buffer).contains("Tasks pending today: 2"));

    // live: the counts are read on every draw
    eval(
        &mut in_lua,
        "dooit.workspaces()[1]:add_todo{description = 'x', due = '2026-12-25 20:00'}",
    );
    let screen = text(&render(&mut in_lua, 100, 28));
    assert!(screen.contains("Tasks pending today: 3"), "{screen}");
}

#[test]
fn the_dashboard_runs_on_every_draw() {
    let lua = "draws = 0
               dooit.dashboard(function()
                 draws = draws + 1
                 return {'[red]literal[/]', 'draw ' .. draws, 'two\\nlines'}
               end)";
    let mut app = started("", lua);
    let buffer = screen(&mut app);
    let screen_text = text(&buffer);
    assert!(screen_text.contains("[red]literal[/]"), "{screen_text}");
    assert!(screen_text.contains("draw 1"), "{screen_text}");
    // a multi-line entry keeps its shape: both lines start in one column
    assert_eq!(cell_of(&buffer, "two").0, cell_of(&buffer, "lines").0);
    let screen_text = text(&render(&mut app, WIDTH, HEIGHT));
    assert!(screen_text.contains("draw 2"), "{screen_text}");
}

#[test]
fn a_nil_or_failing_dashboard_falls_back_to_toml() {
    let toml = "[dashboard]\nlines = [\"From TOML\"]\n";
    let lua = "mode = 'nil'
               dooit.dashboard(function()
                 if mode == 'nil' then return nil end
                 if mode == 'error' then error('oops') end
                 return {'From Lua', true}
               end)";
    let mut app = started(toml, lua);
    assert!(text(&screen(&mut app)).contains("From TOML"));
    app.tick();
    assert_eq!(take_notification(&mut app), None);

    eval(&mut app, "mode = 'error'");
    assert!(text(&screen(&mut app)).contains("From TOML"));
    app.tick();
    assert_eq!(
        take_notification(&mut app),
        Some((
            Level::Error,
            "the dashboard failed: config.lua:4: oops".into()
        ))
    );
    screen(&mut app);
    app.tick();
    assert_eq!(take_notification(&mut app), None);

    eval(&mut app, "mode = 'bad'");
    assert!(text(&screen(&mut app)).contains("From TOML"));
    app.tick();
    assert_eq!(
        take_notification(&mut app),
        Some((
            Level::Error,
            "the dashboard failed: expected text, styled text or a list of them, got boolean"
                .into()
        ))
    );
}

#[test]
fn the_dashboard_function_can_be_removed() {
    let lua = "dooit.dashboard(function() return {'From Lua'} end)
               dooit.dashboard(nil)";
    let mut app = started("", lua);
    assert!(text(&screen(&mut app)).contains("Welcome to Dooit!"));
}
