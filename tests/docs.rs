//! The docs site (`site/docs`) against the code: every setting, action, Lua
//! event and function is documented, and the examples work.
//!
//! Examples are fenced ```toml and ```lua blocks. Each TOML block must load
//! with no problems, with the page's Lua blocks (all of them, joined) as
//! `config.lua`; each Lua block must load and start on its own. A block
//! showing a mistake on purpose is marked with a `<!-- no-check ... -->`
//! line just before it.

mod common;

use std::path::Path;

use common::{app, render};
use dooit::app::{Action, App, BarOverlay, Mode};
use dooit::appearance::BorderKind;
use dooit::bar::Glyph;
use dooit::config::{self, keys::UNBIND};
use dooit::dashboard::{Align, PLACEHOLDERS};
use dooit::format::{Children, TodoColumn};
use dooit::lua::{self, EVENTS, FORMATTERS, LuaSource};
use dooit::notify::Level;
use dooit::store::{Store, TodoParent};
use dooit::theme::{BUILTIN_THEMES, COLOR_NAMES};
use strum::VariantNames;

const TOML_PAGE: &str = "site/docs/configuration/toml.md";
const LUA_PAGE: &str = "site/docs/configuration/lua.md";
const MIGRATION_PAGE: &str = "site/docs/extra/migrating_to_v4.md";

fn page(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Whether `page` names `word` as code: `` `word` ``, `word =` or `"word"`
fn names(page: &str, word: &str) -> bool {
    [
        format!("`{word}`"),
        format!("{word} ="),
        format!("\"{word}\""),
    ]
    .iter()
    .any(|form| page.contains(form.as_str()))
}

fn assert_names(page: &str, file: &str, words: impl IntoIterator<Item = impl AsRef<str>>) {
    let missing: Vec<String> = words
        .into_iter()
        .map(|w| w.as_ref().to_string())
        .filter(|w| !names(page, w))
        .collect();
    assert!(missing.is_empty(), "{file} doesn't mention {missing:?}");
}

/// The starter file (`dooit config init`) uncommented: it shows every
/// setting (a config test makes sure)
fn starter_file() -> toml::Table {
    let text: Vec<&str> = config::TEMPLATE_TOML
        .lines()
        .map(|l| l.strip_prefix("# ").unwrap_or(l))
        .collect();
    toml::from_str(&text.join("\n")).unwrap()
}

/// What a styled entry (`pending = { text = "o", color = "red" }`) is made
/// of; its parts are explained once rather than for every entry
const ENTRY_PARTS: &[&str] = &["text", "label", "color", "bg", "bold"];

/// Checks every setting in `table`, at `path`, is in the page under its
/// section's header
fn assert_documented(toml: &str, table: &toml::Table, path: &[&str]) {
    for (name, value) in table {
        let mut inner = path.to_vec();
        inner.push(name);
        match value.as_table() {
            Some(entry) if entry.keys().all(|k| ENTRY_PARTS.contains(&k.as_str())) => {
                assert_names(toml, TOML_PAGE, entry.keys().chain([name]));
            }
            Some(table) => {
                assert_documented(toml, table, &inner);
                continue;
            }
            None => assert_names(toml, TOML_PAGE, [name]),
        }
        if !path.is_empty() {
            let header = format!("[{}]", path.join("."));
            assert!(toml.contains(&header), "{TOML_PAGE} has no {header}");
        }
    }
}

#[test]
fn every_setting_is_documented() {
    let toml = page(TOML_PAGE);
    let mut starter = starter_file();
    // sections with their own rules, checked below
    let mut own_rules = Vec::new();
    for name in ["themes", "keys", "bar"] {
        let header = format!("[{name}");
        assert!(toml.contains(&header), "{TOML_PAGE} has no {header}");
        own_rules.push(starter.remove(name).unwrap());
    }
    assert_documented(&toml, &starter, &[]);

    // [[bar]]: every type and its settings
    assert!(toml.contains("[[bar]]"));
    for kind in dooit::bar::widget_types() {
        let entry = format!("type = \"{kind}\"");
        assert!(toml.contains(&entry), "{TOML_PAGE} has no {entry} example");
    }
    for entry in own_rules[2].as_array().unwrap() {
        let entry = entry.as_table().unwrap();
        assert_names(&toml, TOML_PAGE, entry.keys());
    }
    let modes = Mode::VARIANTS.iter().map(|m| m.to_lowercase());
    assert_names(&toml, TOML_PAGE, modes);
    assert_names(&toml, TOML_PAGE, ["label"]);
    assert_names(&toml, TOML_PAGE, Glyph::VARIANTS);

    // [keys] and [themes]
    assert_names(&toml, TOML_PAGE, ["action", "args", "help", "group", "run"]);
    assert_names(&toml, TOML_PAGE, [UNBIND, "extends"]);
    assert!(toml.contains("[themes."));
    assert_names(&toml, TOML_PAGE, COLOR_NAMES);
    assert_names(&toml, TOML_PAGE, BUILTIN_THEMES);

    // the values settings take
    assert_names(&toml, TOML_PAGE, BorderKind::VARIANTS);
    assert_names(&toml, TOML_PAGE, ["heavy", "hidden"]);
    assert_names(&toml, TOML_PAGE, Align::VARIANTS);
    assert_names(&toml, TOML_PAGE, Children::VARIANTS);
    assert_names(&toml, TOML_PAGE, TodoColumn::VARIANTS);
    assert_names(&toml, TOML_PAGE, PLACEHOLDERS.map(|p| format!("{{{p}}}")));
    assert_names(
        &toml,
        TOML_PAGE,
        ["done", "total", "remaining", "percent", "workspaces"].map(|p| format!("{{{p}}}")),
    );
    assert_names(
        &toml,
        TOML_PAGE,
        [
            "DOOIT_WORKSPACE",
            "DOOIT_WORKSPACE_ID",
            "DOOIT_DESCRIPTION",
            "DOOIT_ID",
            "DOOIT_STATUS",
            "DOOIT_DUE",
            "DOOIT_URGENCY",
            "DOOIT_EFFORT",
        ],
    );
}

#[test]
fn every_action_is_documented_with_its_arguments() {
    let toml = page(TOML_PAGE);
    assert_names(&toml, TOML_PAGE, Action::VARIANTS.iter());
    // the arguments: `edit`'s column, `notify`'s message and level, `set_theme`'s name
    assert_names(&toml, TOML_PAGE, ["column", "message", "level", "name"]);
    assert_names(&toml, TOML_PAGE, TodoColumn::VARIANTS.iter());
    assert_names(&toml, TOML_PAGE, Level::VARIANTS.iter());
}

/// An app with an empty `config.lua` and a workspace
fn lua_app() -> App {
    let mut store = Store::open_in_memory().unwrap();
    store.add_workspace(None, "Work").unwrap();
    let mut app = app(store);
    let problems = lua::load(&mut app, &LuaSource::new("config.lua", ""));
    assert!(problems.is_empty(), "{problems:?}");
    app
}

/// The names in the global `dooit` table
fn lua_functions() -> Vec<String> {
    let names = lua::eval(
        &mut lua_app(),
        "local names = {} for name in pairs(dooit) do names[#names + 1] = name end \
         table.sort(names) return table.concat(names, ' ')",
    )
    .unwrap();
    names.split(' ').map(str::to_string).collect()
}

/// The keys an option table takes, from the error for an unknown one in
/// `code` (`unknown field `x`, expected one of `a`, `b``)
fn option_keys(code: &str) -> Vec<String> {
    let error = lua::eval(&mut lua_app(), code).unwrap_err();
    let names: Vec<&str> = error.split('`').skip(1).step_by(2).collect();
    assert!(names.len() > 2, "{error}");
    names[1..].iter().map(|n| n.to_string()).collect()
}

#[test]
fn every_lua_event_and_function_is_documented() {
    let lua = page(LUA_PAGE);
    let functions = lua_functions();
    assert!(functions.len() > 10, "{functions:?}");
    for function in functions {
        let written = format!("dooit.{function}");
        assert!(
            lua.contains(&written),
            "{LUA_PAGE} doesn't mention {written}"
        );
    }
    assert_names(&lua, LUA_PAGE, EVENTS);
    assert_names(&lua, LUA_PAGE, FORMATTERS);
    assert_names(&lua, LUA_PAGE, lua::values::TODO_FIELDS);
    assert_names(&lua, LUA_PAGE, lua::values::WORKSPACE_FIELDS);
    let style = option_keys("dooit.styled('x', {unknown = 1})");
    assert_names(&lua, LUA_PAGE, style);
    let settable = option_keys("dooit.workspaces()[1]:add_todo{unknown = 1}");
    assert_names(&lua, LUA_PAGE, settable);
    // handle methods: their names aren't listed anywhere in the code
    for method in [
        "todo:toggle_complete()",
        "todo:set{",
        "todo:add_todo(",
        "workspace:add_todo(",
        "workspace:add_workspace(",
        "workspace:set{",
        "todo:remove()",
        "workspace:remove()",
    ] {
        assert!(lua.contains(method), "{LUA_PAGE} doesn't mention {method}");
    }
}

/// A fenced code block of a page
struct Block {
    lang: String,
    code: String,
    /// The line of the opening fence
    line: usize,
    checked: bool,
}

fn blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = text.lines().enumerate();
    let mut previous = "";
    while let Some((number, line)) = lines.next() {
        if let Some(lang) = line.strip_prefix("```") {
            let mut code = String::new();
            for (_, inner) in lines.by_ref() {
                if inner.starts_with("```") {
                    break;
                }
                code.push_str(inner);
                code.push('\n');
            }
            blocks.push(Block {
                lang: lang.trim().to_string(),
                code,
                line: number + 1,
                checked: !previous.trim_start().starts_with("<!-- no-check"),
            });
        }
        if !line.trim().is_empty() {
            previous = line;
        }
    }
    blocks
}

/// Workspaces with todos (one due today, one overdue), so formatters, widgets and the
/// dashboard all have something to show
fn sample() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let work = store.add_workspace(None, "Work").unwrap();
    let report = store
        .add_todo(
            TodoParent::Workspace(work),
            "Write the !report @work https://x.org",
        )
        .unwrap();
    let mut todo = store.todo(report).unwrap().clone();
    todo.due = Some(common::now());
    todo.urgency = 3;
    todo.effort = 2;
    store.save_todo(todo).unwrap();
    store
        .add_todo(TodoParent::Todo(report), "Gather numbers")
        .unwrap();
    let rent = store
        .add_todo(TodoParent::Workspace(work), "Pay rent")
        .unwrap();
    let mut todo = store.todo(rent).unwrap().clone();
    todo.due = Some(common::now() - chrono::TimeDelta::days(1));
    store.save_todo(todo).unwrap();
    store.add_workspace(Some(work), "Later").unwrap();
    store
}

/// Loads `toml` and `lua` as dooit starts, draws the screen (with and
/// without a workspace highlighted) and runs a round of Lua; what went wrong
fn try_config(toml: &str, lua: Option<&str>) -> Vec<String> {
    let (config, mut problems) = config::load_str(toml, None);
    let mut app = app(sample());
    let source = lua.map(|code| LuaSource::new("config.lua", code));
    let mut wrong = config::apply_with_lua(&mut app, &config, &mut problems, source.as_ref());
    wrong.extend(problems.messages);
    app.start();
    let mut check = |app: &mut App| {
        render(app, 120, 40);
        app.run_lua();
        if let Some(BarOverlay::Notification(n)) = &app.overlay
            && n.level == Level::Error
        {
            wrong.push(n.message.to_string());
        }
    };
    check(&mut app);
    for key in ["j", "tab", "j"] {
        app.handle_key(key);
    }
    check(&mut app);
    wrong
}

fn check_examples(file: &str) {
    let text = page(file);
    let blocks = blocks(&text);
    let lua: String = blocks
        .iter()
        .filter(|b| b.lang == "lua" && b.checked)
        .map(|b| b.code.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let lua = (!lua.is_empty()).then_some(lua.as_str());
    let mut checked = 0;
    for block in blocks.iter().filter(|b| b.checked) {
        let wrong = match block.lang.as_str() {
            "toml" => try_config(&block.code, lua),
            "lua" => try_config("", Some(&block.code)),
            _ => continue,
        };
        assert!(
            wrong.is_empty(),
            "{file}, the {} block on line {}: {wrong:?}",
            block.lang,
            block.line
        );
        checked += 1;
    }
    assert!(checked > 0, "{file} has no examples");
    if let Some(lua) = lua {
        run_every_action(file, lua);
    }
}

/// Runs each action the page's Lua defines, each on a fresh start (with no
/// arguments, a todo highlighted, and `dooit.run` doing nothing so no command
/// really runs)
fn run_every_action(file: &str, code: &str) {
    let started = || {
        let (config, mut problems) = config::load_str("", None);
        let mut app = app(sample());
        let source = LuaSource::new("config.lua", code);
        config::apply_with_lua(&mut app, &config, &mut problems, Some(&source));
        app.start();
        for key in ["j", "tab", "j"] {
            app.handle_key(key);
        }
        lua::eval(&mut app, "dooit.run = function() end").unwrap();
        app.overlay = None;
        app
    };
    let actions = started().lua_actions();
    assert_eq!(
        actions.is_empty(),
        !code.contains("dooit.action("),
        "{actions:?}"
    );
    for action in actions {
        let mut app = started();
        let result = app.run_action(&action, &[]);
        app.run_lua();
        let error = match &app.overlay {
            Some(BarOverlay::Notification(n)) if n.level == Level::Error => {
                Some(n.message.to_string())
            }
            _ => result.err(),
        };
        assert_eq!(error, None, "{file}: the {action} action failed");
    }
}

#[test]
fn toml_page_examples_load_cleanly() {
    check_examples(TOML_PAGE);
}

#[test]
fn lua_page_examples_load_cleanly() {
    check_examples(LUA_PAGE);
}

#[test]
fn migration_guide_examples_load_cleanly() {
    check_examples(MIGRATION_PAGE);
}
