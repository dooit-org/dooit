//! `config.lua`: events, timers, actions, `dooit.run`, notifications and the
//! live item handles, driven against an in-memory database

mod common;

use std::time::Duration;

use chrono::TimeDelta;
use common::{app, now, press};
use dooit::app::{App, BarOverlay, Job};
use dooit::config;
use dooit::lua::{self, LuaSource};
use dooit::notify::{Level, Notice};
use dooit::shell::{Failure, Outcome};
use dooit::store::{Id, Store, TodoParent};

/// Work holding "a" and "b" (with child "b1"), then Home holding "milk"
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    store.add_todo(TodoParent::Workspace(work), "a").unwrap();
    let b = store.add_todo(TodoParent::Workspace(work), "b").unwrap();
    store.add_todo(TodoParent::Todo(b), "b1").unwrap();
    let home = store.add_workspace(None, "Home").unwrap();
    store.add_todo(TodoParent::Workspace(home), "milk").unwrap();
    store
}

/// An app with `toml` and `lua` loaded the way dooit starts, and the
/// startup notice
fn load(store: Store, toml: &str, lua: &str) -> (App, Option<Notice>) {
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

fn started(lua: &str) -> App {
    let (app, notice) = load(sample(), "", lua);
    assert_eq!(notice, None);
    app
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

fn todo_named(app: &App, name: &str) -> Id {
    app.store
        .todos()
        .find(|t| t.description == name)
        .map(|t| t.id)
        .unwrap()
}

/// Highlights Work's "b"
fn select_b(app: &mut App) {
    press(app, &["j", "tab", "j", "j"]);
}

#[test]
fn handles_read_the_live_items() {
    let mut app = started("");
    assert_eq!(eval(&mut app, "dooit.current_workspace()"), "nil");
    assert_eq!(eval(&mut app, "#dooit.workspaces()"), "2");
    assert_eq!(eval(&mut app, "dooit.workspaces()[2].description"), "Home");

    select_b(&mut app);
    assert_eq!(
        eval(&mut app, "dooit.current_workspace().description"),
        "Work"
    );
    assert_eq!(eval(&mut app, "dooit.current_todo().description"), "b");
    assert_eq!(
        eval(&mut app, "dooit.current_todo().todos[1].description"),
        "b1"
    );
    assert_eq!(
        eval(&mut app, "dooit.current_todo().todos[1].parent.description"),
        "b"
    );
    assert_eq!(
        eval(
            &mut app,
            "dooit.current_todo().todos[1].workspace.description"
        ),
        "Work"
    );
    assert_eq!(eval(&mut app, "dooit.current_todo().parent"), "nil");
    assert_eq!(eval(&mut app, "dooit.current_workspace().parent"), "nil");
    assert_eq!(eval(&mut app, "#dooit.current_workspace().todos"), "2");
    assert_eq!(
        eval(
            &mut app,
            "dooit.current_todo() == dooit.current_workspace().todos[2]"
        ),
        "true"
    );

    // fields of a todo
    let b = todo_named(&app, "b");
    assert_eq!(eval(&mut app, "dooit.current_todo().id"), b.to_string());
    let fields = "local t = dooit.current_todo(); return table.concat({t.status, \
                  tostring(t.is_pending), tostring(t.is_completed), tostring(t.is_overdue), \
                  tostring(t.is_due_today), tostring(t.due), t.effort, t.urgency, \
                  tostring(t.recurrence)}, ' ')";
    assert_eq!(
        eval(&mut app, fields),
        "pending true false false false nil 0 1 nil"
    );
    eval(
        &mut app,
        "dooit.current_todo():set{due = '2026-12-25 09:00', recurrence = '1w', effort = 3}",
    );
    assert_eq!(
        eval(&mut app, fields),
        "overdue true false true true 2026-12-25 09:00:00 3 1 1w"
    );

    // a sub-workspace's parent
    eval(
        &mut app,
        "dooit.workspaces()[1]:add_workspace{description = 'Sub'}",
    );
    assert_eq!(
        eval(
            &mut app,
            "dooit.workspaces()[1].workspaces[1].parent.description"
        ),
        "Work"
    );

    assert_eq!(eval(&mut app, "dooit.mode()"), "NORMAL");
    assert_eq!(eval(&mut app, "dooit.theme().primary"), "#8FBCBB");
    assert_eq!(eval(&mut app, "dooit.theme().name"), "dooit-nord");
    app.set_theme("dooit-gruvbox").unwrap();
    assert_eq!(eval(&mut app, "dooit.theme().name"), "dooit-gruvbox");
}

#[test]
fn todos_filters_by_status_and_workspace() {
    let mut app = started("");
    let b1 = todo_named(&app, "b1");
    app.set_todo_field(b1, dooit::store::TodoField::Pending(false))
        .unwrap();
    let names = |app: &mut App, filter: &str| {
        let code = format!(
            "local out = {{}} for _, t in ipairs(dooit.todos({filter})) do \
             out[#out + 1] = t.description end return table.concat(out, ',')"
        );
        eval(app, &code)
    };
    assert_eq!(names(&mut app, ""), "a,b,b1,milk");
    // b1 was b's last pending child, so b completed too (decision B)
    assert_eq!(names(&mut app, "{status = 'completed'}"), "b,b1");
    assert_eq!(names(&mut app, "{status = 'pending'}"), "a,milk");
    assert_eq!(
        names(&mut app, "{workspace = dooit.workspaces()[2]}"),
        "milk"
    );
    assert_eq!(
        lua::eval(&mut app, "dooit.todos{status = 'pendng'}"),
        Err(
            "eval:1: status: unknown variant `pendng`, expected one of `pending`, `completed`, \
             `overdue`"
                .into()
        )
    );
}

#[test]
fn a_misspelt_field_is_an_error_with_a_suggestion() {
    let mut app = started("");
    assert_eq!(
        lua::eval(&mut app, "dooit.workspaces()[1].descripton"),
        Err("eval:1: workspace: unknown field 'descripton', did you mean 'description'?".into())
    );
}

#[test]
fn a_handle_to_a_removed_item_reads_nil() {
    let mut app = started(
        "removed = {}
         dooit.on('todo_removed', function(t) removed[#removed + 1] = t.description end)",
    );
    select_b(&mut app);
    eval(&mut app, "t = dooit.current_todo(); child = t.todos[1]");
    press(&mut app, &["x", "x", "y"]);
    take_notification(&mut app);
    assert_eq!(eval(&mut app, "t.description"), "nil");
    assert_eq!(eval(&mut app, "t.id"), "nil");
    assert_eq!(eval(&mut app, "t.todos"), "nil");
    assert_eq!(eval(&mut app, "child.status"), "nil");
    // the removed events get the last values, parents first
    assert_eq!(eval(&mut app, "table.concat(removed, ',')"), "b,b1");
    // a method on it does nothing and returns nil, without an error
    for method in [
        "t:toggle_complete()",
        "t:set{description = 'x'}",
        "t:set{due = 'not a date'}",
        "t:add_todo('x')",
        "t:remove()",
    ] {
        assert_eq!(eval(&mut app, method), "nil", "{method}");
    }
    let ws = eval(
        &mut app,
        "w = dooit.workspaces()[1]; w:remove(); return w.id",
    );
    assert_eq!(ws, "nil");
    for method in [
        "w:set{description = 'x'}",
        "w:add_todo('x')",
        "w:add_workspace('x')",
        "w:remove()",
    ] {
        assert_eq!(eval(&mut app, method), "nil", "{method}");
    }
    assert_eq!(eval(&mut app, "#dooit.todos{workspace = w}"), "0");
    // nothing was added or changed anywhere
    assert_eq!(
        eval(&mut app, "#dooit.workspaces() .. ' ' .. #dooit.todos()"),
        "1 1"
    );
    assert_eq!(take_notification(&mut app), None);
}

#[test]
fn a_handle_never_reaches_a_new_item_that_took_its_id() {
    let mut app = started("");
    // "milk" and "Home" are the newest: SQLite gives their ids to the next
    // items added once they're removed
    eval(
        &mut app,
        "home = dooit.workspaces()[2]; milk = home.todos[1]
         home_id, milk_id = home.id, milk.id
         milk:remove()
         bread = dooit.workspaces()[1]:add_todo('bread')
         home:remove()
         shop = dooit.workspaces()[1]:add_workspace('Shop')",
    );
    // the ids were reused...
    assert_eq!(eval(&mut app, "bread.id == milk_id"), "true");
    assert_eq!(eval(&mut app, "shop.id == home_id"), "true");
    // ...but the old handles still read nil and change nothing
    assert_eq!(eval(&mut app, "milk.description"), "nil");
    assert_eq!(eval(&mut app, "home.description"), "nil");
    assert_eq!(eval(&mut app, "milk == bread or home == shop"), "false");
    eval(
        &mut app,
        "milk:set{description = 'x'}; home:set{description = 'x'}",
    );
    assert_eq!(
        eval(&mut app, "shop.description .. ' ' .. bread.description"),
        "Shop bread"
    );
    // fresh handles reach the new items
    assert_eq!(
        eval(&mut app, "dooit.workspaces()[1].workspaces[1] == shop"),
        "true"
    );
}

#[test]
fn an_event_handle_never_reaches_an_item_that_took_its_id_meanwhile() {
    // the first handler removes the todo and adds one taking its id; the
    // second gets the event's handle afterwards
    let mut app = started(
        "seen = 'none'
         dooit.on('todo_urgency_changed', function(t)
           local ws = t.workspace
           t:remove()
           ws:add_todo('newcomer')
         end)
         dooit.on('todo_urgency_changed', function(t) seen = tostring(t.description) end)",
    );
    // Home's "milk" is the newest todo
    press(&mut app, &["j", "j", "tab", "j", "="]);
    assert_eq!(
        eval(&mut app, "dooit.workspaces()[2].todos[1].description"),
        "newcomer"
    );
    assert_eq!(eval(&mut app, "seen"), "nil");
}

#[test]
fn handles_to_items_another_program_replaced_read_nil() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    let mut store = Store::open(&path).unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    store.add_todo(TodoParent::Workspace(work), "a").unwrap();
    store.add_todo(TodoParent::Workspace(work), "b").unwrap();
    let (mut app, _) = load(store, "", "");
    eval(
        &mut app,
        "work = dooit.workspaces()[1]; a = work.todos[1]; b = work.todos[2]; b_id = b.id",
    );
    // another program removes "b" (the newest) and adds a todo, which gets
    // its id
    let other = rusqlite::Connection::open(&path).unwrap();
    let b = todo_named(&app, "b");
    other
        .execute_batch(&format!(
            "DELETE FROM todo WHERE id = {b};
             INSERT INTO todo (order_index, description, effort, urgency, pending, parent_workspace_id)
             VALUES (1, 'imposter', 0, 1, 1, (SELECT parent_workspace_id FROM todo WHERE description = 'a'));"
        ))
        .unwrap();
    assert!(app.reload_if_changed());
    assert_eq!(todo_named(&app, "imposter"), b);
    assert_eq!(eval(&mut app, "b.description"), "nil");
    assert_eq!(eval(&mut app, "work.todos[2].id == b_id"), "true");
    // items it didn't touch keep their handles
    assert_eq!(
        eval(&mut app, "a.description .. ' ' .. work.description"),
        "a Work"
    );
}

#[test]
fn changes_through_methods_are_saved_and_fire_events() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dooit.db");
    let mut store = Store::open(&path).unwrap();
    let ws = store.add_workspace(None, "Work").unwrap();
    store.add_todo(TodoParent::Workspace(ws), "a").unwrap();
    let (mut app, notice) = load(
        store,
        "",
        "log = {}
         local function note(...) log[#log + 1] = table.concat({...}, ' ') end
         dooit.on('todo_status_changed', function(t, old, new) note('status', t.description, old, new) end)
         dooit.on('todo_due_changed', function(t, old, new) note('due', t.description, tostring(old), new) end)
         dooit.on('todo_effort_changed', function(t, old, new) note('effort', old, new) end)
         dooit.on('todo_urgency_changed', function(t, old, new) note('urgency', old, new) end)
         dooit.on('todo_recurrence_changed', function(t, old, new) note('recurrence', tostring(old), new) end)
         dooit.on('todo_description_changed', function(t, old, new) note('description', old, new) end)
         dooit.on('workspace_description_changed', function(w, old, new) note('workspace', old, new) end)",
    );
    assert_eq!(notice, None);

    eval(
        &mut app,
        "local ws = dooit.workspaces()[1]
         local a = ws.todos[1]
         a:set{description = 'A', due = '2026-12-31', effort = 2, urgency = 3}
         local child = a:add_todo{description = 'child'}
         a:toggle_complete()
         child:set{recurrence = '2d'}
         ws:set{description = 'Office'}
         ws:add_todo('new')
         ws:add_workspace{description = 'Sub'}",
    );
    assert_eq!(
        eval(&mut app, "table.concat(log, '; ')"),
        "description a A; due A nil 2026-12-31 00:00:00; effort 0 2; urgency 1 3; \
         description  child; status A pending completed; status child pending completed; \
         recurrence nil 2d; status child completed pending; status A completed pending; \
         due child nil 2026-12-25 10:30:00; workspace Work Office; description  new; \
         workspace  Sub"
    );

    // all saved
    drop(app);
    let store = Store::open(&path).unwrap();
    let names: Vec<&str> = store.todos().map(|t| t.description.as_str()).collect();
    assert!(names.contains(&"A") && names.contains(&"child") && names.contains(&"new"));
    let a = store.todos().find(|t| t.description == "A").unwrap();
    assert_eq!((a.effort, a.urgency, a.pending), (2, 3, true));
    let descriptions: Vec<&str> = store.workspaces().map(|w| w.description.as_str()).collect();
    assert!(descriptions.contains(&"Office") && descriptions.contains(&"Sub"));
}

#[test]
fn adding_from_lua_fires_what_adding_with_keys_does() {
    let lua = "log = {}
         local function note(...) log[#log + 1] = table.concat({...}, ' ') end
         dooit.on('workspace_description_changed', function(w, old, new) note('workspace', old, new) end)
         dooit.on('todo_description_changed', function(t, old, new) note('todo', old, new) end)
         dooit.on('todo_status_changed', function(t, old, new) note('status', t.description, old, new) end)";

    // with keys: a sub-workspace of Home, and a todo under Home's completed
    // "milk", each typed in
    let mut keys = started(lua);
    press(&mut keys, &["j", "j", "A"]);
    keys.handle_paste("Shop");
    press(&mut keys, &["enter", "k", "tab", "j", "c", "A"]);
    keys.handle_paste("oat");
    press(&mut keys, &["enter"]);
    let by_keys = eval(&mut keys, "table.concat(log, '; ')");

    // the same from Lua
    let mut from_lua = started(lua);
    eval(
        &mut from_lua,
        "local home = dooit.workspaces()[2]
         home:add_workspace('Shop')
         local milk = home.todos[1]
         milk:toggle_complete()
         milk:add_todo('oat')",
    );
    let by_lua = eval(&mut from_lua, "table.concat(log, '; ')");
    assert_eq!(by_lua, by_keys);
    assert_eq!(
        by_lua,
        "workspace  Shop; status milk pending completed; status milk completed pending; todo  oat"
    );
}

#[test]
fn set_parses_like_the_editor_and_reports_bad_values() {
    let mut app = started("");
    select_b(&mut app);
    for (code, message) in [
        ("{due = 'someday'}", "invalid due date 'someday'"),
        ("{effort = 'lots'}", "Effort must be a whole number"),
        ("{recurrence = '1y'}", "Invalid recurrence format"),
        (
            "{descripton = 'x'}",
            "unknown field `descripton`, expected one of `description`, `due`, `effort`, \
             `urgency`, `recurrence`",
        ),
        (
            "{status = 'x'}",
            "status can't be set; use todo:toggle_complete()",
        ),
        ("{due = true}", "due: expected text"),
        ("{effort = {}}", "effort: expected text"),
        ("{urgency = 2.5}", "urgency: expected text"),
    ] {
        assert_eq!(
            lua::eval(&mut app, &format!("dooit.current_todo():set{code}")),
            Err(format!("eval:1: {message}")),
            "{code}"
        );
    }
    // nothing changed on a bad field, even with good ones beside it
    assert_eq!(
        lua::eval(
            &mut app,
            "dooit.current_todo():set{effort = 5, due = 'nope'}"
        ),
        Err("eval:1: invalid due date 'nope'".into())
    );
    assert_eq!(eval(&mut app, "dooit.current_todo().effort"), "0");
    // false or "" clears
    eval(&mut app, "dooit.current_todo():set{due = 'dec 31'}");
    assert_eq!(
        eval(&mut app, "dooit.current_todo().due"),
        "2026-12-31 00:00:00"
    );
    eval(&mut app, "dooit.current_todo():set{due = false}");
    assert_eq!(eval(&mut app, "dooit.current_todo().due"), "nil");
}

#[test]
fn key_changes_fire_events_too() {
    let mut app = started(
        "log = {}
         dooit.on('todo_status_changed', function(t, old, new) log[#log + 1] = t.description .. ' ' .. new end)
         dooit.on('todo_urgency_changed', function(t, old, new) log[#log + 1] = 'urgency ' .. new end)",
    );
    select_b(&mut app);
    press(&mut app, &["c", "="]);
    // completing b completes b1 too (decision B)
    assert_eq!(
        eval(&mut app, "table.concat(log, ', ')"),
        "b completed, b1 completed, urgency 2"
    );
}

#[test]
fn selection_and_mode_events() {
    let mut app = started(
        "log = {}
         dooit.on('workspace_selected', function(w) log[#log + 1] = 'ws ' .. tostring(w and w.description) end)
         dooit.on('todo_selected', function(t) log[#log + 1] = 'todo ' .. tostring(t and t.description) end)
         dooit.on('mode_changed', function(old, new) log[#log + 1] = old .. '>' .. new end)",
    );
    press(&mut app, &["j", "tab", "j", "i", "escape", "tab", "j"]);
    assert_eq!(
        eval(&mut app, "table.concat(log, ', ')"),
        "ws Work, todo a, NORMAL>INSERT, INSERT>NORMAL, ws Home, todo nil"
    );
}

#[test]
fn startup_and_shutdown() {
    let mut app = started(
        "log = {}
         dooit.on('startup', function() log[#log + 1] = 'up' end)
         dooit.on('shutdown', function() log[#log + 1] = 'down' end)",
    );
    assert_eq!(eval(&mut app, "table.concat(log, ',')"), "up");
    app.shutdown();
    assert_eq!(eval(&mut app, "table.concat(log, ',')"), "up,down");
}

#[test]
fn timers_run_on_their_interval() {
    let mut app = started("n = 0; dooit.every(2, function() n = n + 1 end)");
    assert!(app.next_wake().unwrap() <= Duration::from_secs(2));
    let at = |app: &mut App, secs: i64| {
        app.fixed_now = Some(now() + TimeDelta::seconds(secs));
        app.tick();
    };
    at(&mut app, 1);
    assert_eq!(eval(&mut app, "n"), "0");
    at(&mut app, 2);
    assert_eq!(eval(&mut app, "n"), "1");
    assert_eq!(app.next_wake(), Some(Duration::from_secs(2)));
    // behind by more than one interval: runs once, not once per missed turn
    at(&mut app, 9);
    assert_eq!(eval(&mut app, "n"), "2");
    at(&mut app, 10);
    assert_eq!(eval(&mut app, "n"), "2");
    at(&mut app, 11);
    assert_eq!(eval(&mut app, "n"), "3");
}

#[test]
fn a_failing_timer_is_notified_once_per_error() {
    let mut app = started("dooit.every(1, function() error('broken') end)");
    for secs in 1..=3 {
        app.fixed_now = Some(now() + TimeDelta::seconds(secs));
        app.tick();
        let expected = (secs == 1).then(|| (Level::Error, "config.lua:1: broken".to_string()));
        assert_eq!(take_notification(&mut app), expected, "{secs}");
    }
}

#[test]
fn lua_actions_are_bound_from_toml_with_args_and_shown_in_help() {
    let (mut app, notice) = load(
        sample(),
        "[keys]\n\"<ctrl+g>\" = { action = \"greet\", args = [\"world\", \"!\"] }\n\"H\" = \"plain\"\n",
        "dooit.action('greet', function(who, mark) dooit.notify('hello ' .. who .. mark, 'warning') end, 'Say hello')
         dooit.action('plain', function() dooit.notify('plain') end)",
    );
    assert_eq!(notice, None);
    press(&mut app, &["ctrl+g"]);
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Warning, "hello world!".into()))
    );
    press(&mut app, &["H"]);
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Info, "plain".into()))
    );

    let rows: Vec<(String, String)> = app
        .help_groups()
        .into_iter()
        .flat_map(|g| g.rows)
        .map(|r| (r.keys, r.description))
        .collect();
    assert!(
        rows.contains(&("<ctrl+g>".into(), "Say hello".into())),
        "{rows:?}"
    );
    // no help text: the name, like built-in actions without one
    assert!(rows.contains(&("H".into(), "plain".into())), "{rows:?}");
    // Lua actions get a section of their own
    let groups = app.help_groups();
    let yours = groups.iter().find(|g| g.name == "Your actions").unwrap();
    assert!(yours.rows.iter().any(|r| r.keys == "H"), "{yours:?}");
}

#[test]
fn a_misspelt_lua_action_in_keys_is_suggested() {
    let (_, notice) = load(
        sample(),
        "[keys]\n\"<ctrl+g>\" = \"gret\"\n",
        "dooit.action('greet', function() end)",
    );
    assert_eq!(
        notice.unwrap().messages,
        ["keys.<ctrl+g> (line 2): unknown value 'gret', did you mean 'greet'?"]
    );
}

#[test]
fn action_names_cant_clash_with_built_ins() {
    for name in ["quit", "run", "none"] {
        let (_, notice) = load(
            sample(),
            "",
            &format!("dooit.action('{name}', function() end)"),
        );
        let notice = notice.unwrap();
        assert_eq!(notice.title, "Problems in config.lua");
        assert_eq!(
            notice.messages,
            [format!(
                "config.lua:1: '{name}' is a built-in action; pick another name"
            )]
        );
    }
}

#[test]
fn load_errors_become_startup_problems() {
    let (mut app, notice) = load(
        sample(),
        "[general]\nconfirm_delete = 3\n",
        "dooit.action('early', function() dooit.notify('still here') end)\n\
         dooit.on('startp', function() end)\n\
         dooit.action('late', function() end)",
    );
    let notice = notice.unwrap();
    assert_eq!(notice.title, "Problems in config.toml and config.lua");
    assert_eq!(notice.messages.len(), 2);
    assert_eq!(
        notice.messages[1],
        "config.lua:2: unknown event 'startp', did you mean 'startup'?"
    );
    // what ran before the error stays
    assert_eq!(app.lua_actions(), ["early"]);
    app.run_action("early", &[]).unwrap();
    app.run_lua();
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Info, "still here".into()))
    );

    let (_, notice) = load(sample(), "", "dooit.on('startup', function()\n");
    let message = &notice.unwrap().messages[0];
    assert!(message.starts_with("config.lua:2:"), "{message}");
}

#[test]
fn an_erroring_callback_notifies_and_dooit_keeps_running() {
    let mut app = started(
        "dooit.action('boom', function() error('it broke') end)
         dooit.on('todo_status_changed', function() local x = nil; return x.field end)",
    );
    app.run_action("boom", &[]).unwrap();
    app.run_lua();
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Error, "config.lua:1: it broke".into()))
    );

    select_b(&mut app);
    press(&mut app, &["c"]);
    let (level, message) = take_notification(&mut app).unwrap();
    assert_eq!(level, Level::Error);
    assert!(
        message.starts_with("config.lua:2: attempt to index"),
        "{message}"
    );
    // the change itself happened, and keys still work
    assert!(
        app.store
            .todo(todo_named(&app, "b"))
            .unwrap()
            .is_completed()
    );
    press(&mut app, &["k"]);
    assert_eq!(eval(&mut app, "dooit.current_todo().description"), "a");
}

#[test]
fn a_call_that_never_ends_is_stopped() {
    let mut app = started("dooit.action('spin', function() while true do end end)");
    dooit::lua::set_time_limit(app.lua.as_ref().unwrap(), Duration::from_millis(50));
    app.run_action("spin", &[]).unwrap();
    app.run_lua();
    let (level, message) = take_notification(&mut app).unwrap();
    assert_eq!(level, Level::Error);
    assert!(
        message.ends_with("took too long, so dooit stopped it"),
        "{message}"
    );
}

#[test]
fn handlers_setting_each_other_off_are_stopped() {
    let mut app = started(
        "n = 0
         dooit.on('todo_status_changed', function(t) n = n + 1; t:toggle_complete() end)",
    );
    press(&mut app, &["j", "tab", "j", "c"]);
    let (level, message) = take_notification(&mut app).unwrap();
    assert_eq!(level, Level::Error);
    assert!(message.contains("kept setting each other off"), "{message}");
    assert_eq!(eval(&mut app, "n"), dooit::app::MAX_ROUNDS.to_string());
}

#[test]
fn notify_checks_its_level() {
    let mut app = started("");
    eval(&mut app, "dooit.notify('careful', 'warning')");
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Warning, "careful".into()))
    );
    assert_eq!(
        lua::eval(&mut app, "dooit.notify('x', 'eror')"),
        Err("eval:1: unknown level 'eror', did you mean 'error'?".into())
    );
}

#[test]
fn every_rejects_tiny_intervals() {
    let (_, notice) = load(sample(), "", "dooit.every(0, function() end)");
    assert_eq!(
        notice.unwrap().messages,
        ["config.lua:1: dooit.every needs at least 0.1 seconds, got 0"]
    );
}

#[test]
fn run_calls_back_with_the_outcome() {
    let mut app = started(
        "dooit.action('fetch', function()
           dooit.run('some command', function(ok, output) dooit.notify(tostring(ok) .. ': ' .. output) end)
         end)",
    );
    app.run_action("fetch", &[]).unwrap();
    app.run_lua();
    app.stop_commands();
    // outcomes injected, as the runner would deliver them
    let job = |id| Job::Lua {
        id: Some(id),
        command: "some command".into(),
    };
    app.command_finished(job(0), Outcome::Success("42".into()));
    app.run_lua();
    assert_eq!(
        take_notification(&mut app),
        Some((Level::Info, "true: 42".into()))
    );

    app.run_action("fetch", &[]).unwrap();
    app.run_lua();
    app.command_finished(
        job(1),
        Outcome::Failure(Failure::Exit {
            code: 2,
            stderr: Some("nope".into()),
        }),
    );
    app.run_lua();
    assert_eq!(
        take_notification(&mut app),
        Some((
            Level::Info,
            "false: `some command` failed with exit code 2: nope".into()
        ))
    );
}

#[cfg(unix)]
#[test]
fn run_runs_in_the_background() {
    let mut app = started(
        "dooit.action('fetch', function()
           dooit.run('echo \"$DOOIT_WORKSPACE\"', function(ok, output) got = output end)
           dooit.run('sleep 0.2; exit 4')
         end)",
    );
    press(&mut app, &["j"]);
    app.run_action("fetch", &[]).unwrap();
    app.run_lua();
    app.wait_for_commands(Duration::from_secs(5));
    assert_eq!(eval(&mut app, "got"), "Work");
    // no callback: a failure is notified
    assert_eq!(
        take_notification(&mut app),
        Some((
            Level::Error,
            "`sleep 0.2; exit 4` failed with exit code 4".to_string()
        ))
    );
}
