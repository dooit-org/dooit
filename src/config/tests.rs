//! Ported from the Python `tests/test_core/test_toml_schema.py`, plus the
//! v4 rules (rename of `format`, rejected keys keep their default, `no_op`)

use super::*;
use crate::app::{App, Settings};
use crate::format::DEFAULT_TODO_LAYOUT;
use crate::keys::{Binding, DEFAULT_KEYS};
use crate::store::Store;

fn load(text: &str) -> (Config, Vec<String>) {
    let (config, problems) = load_str(text, None);
    (config, problems.messages)
}

/// Loads and applies, like startup does
fn applied(text: &str) -> (App, Vec<String>) {
    let (config, mut problems) = load_str(text, None);
    let mut app = App::new(Store::open_in_memory().unwrap());
    apply(&mut app, &config, &mut problems);
    (app, problems.messages)
}

fn binding<'a>(app: &'a App, keys: &str) -> Option<&'a Binding> {
    app.keys
        .bindings()
        .find(|(written, _)| *written == keys)
        .map(|(_, b)| b)
}

#[test]
fn defaults_are_valid() {
    let config = defaults();
    assert_eq!(
        config
            .keys
            .iter()
            .find(|k| k.sequence == "xx")
            .unwrap()
            .binding,
        KeyBinding::Action(Binding::action("remove_node"))
    );
    let bar: Vec<&str> = config
        .get(&["bar"])
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["type"].as_str().unwrap())
        .collect();
    assert_eq!(bar, ["mode", "spacer", "clock", "spacer", "user"]);
    assert_eq!(
        config
            .get(&["todo", "due", "date_format"])
            .unwrap()
            .as_str(),
        Some("%Y-%m-%d")
    );
}

#[test]
fn defaults_match_the_built_in_values() {
    let config = defaults();
    assert_eq!(config.settings(), Settings::default());
    assert_eq!(config.todo_layout(), DEFAULT_TODO_LAYOUT);
    assert_eq!(config.workspace_layout(), ["description"]);
    assert_eq!(config.theme(), "dooit-nord");

    let keys: Vec<(&str, &str)> = config
        .keys
        .iter()
        .map(|k| match &k.binding {
            KeyBinding::Action(b) => (k.sequence.as_str(), b.action.as_str()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(keys, DEFAULT_KEYS);

    assert_eq!(config.dashboard(), crate::dashboard::Dashboard::default());
    assert_eq!(
        config.appearance(),
        crate::appearance::Appearance::default()
    );
}

#[test]
fn applying_the_defaults_changes_nothing() {
    let (app, problems) = applied("");
    assert!(problems.is_empty());
    let fresh = App::new(Store::open_in_memory().unwrap());
    let listed = |app: &App| -> Vec<(String, Binding)> {
        app.keys
            .bindings()
            .map(|(k, b)| (k.to_string(), b.clone()))
            .collect()
    };
    assert_eq!(listed(&app), listed(&fresh));
    assert_eq!(app.settings, fresh.settings);
    assert_eq!(app.todo_layout, fresh.todo_layout);
    assert_eq!(app.formats, fresh.formats);
}

#[test]
fn a_missing_file_is_not_a_problem() {
    let dir = tempfile::tempdir().unwrap();
    let (config, problems) = super::load(&dir.path().join("nope.toml"));
    assert!(problems.is_empty());
    assert_eq!(config, defaults());
}

#[test]
fn only_differences_are_needed() {
    let (config, problems) =
        load("[keys]\n\"D\" = \"remove_node\"\n[todo.status]\noverdue = {text=\"?\"}\n");
    assert!(problems.is_empty(), "{problems:?}");
    let keys = config.get(&["keys"]).unwrap();
    assert_eq!(keys["D"]["action"].as_str(), Some("remove_node"));
    assert_eq!(keys["j"]["action"].as_str(), Some("move_down"));
    let overdue = config.get(&["todo", "status", "overdue"]).unwrap();
    assert_eq!(overdue["text"].as_str(), Some("?"));
    assert_eq!(overdue["color"].as_str(), Some("red"));
    assert_eq!(overdue["bold"].as_bool(), Some(true));
}

#[test]
fn a_syntax_error_gives_the_line_and_uses_the_defaults() {
    let (config, problems) = load("theme = \"dooit-gruvbox\"\n[keys\n");
    assert_eq!(config.theme(), "dooit-nord");
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("line 2"), "{problems:?}");
    assert!(problems[0].starts_with("could not read the file, using defaults"));
}

#[test]
fn every_mistake_is_reported_and_good_settings_survive() {
    let (config, problems) = load(
        "theme = \"dooit-gruvbx\"
[general]
confirm_delete = \"yes\"
expand_todos = true
[layout]
todos = [\"status\", \"descripton\"]
[nonsense]
",
    );
    let report = problems.join("\n");
    assert_eq!(problems.len(), 4, "{report}");
    assert!(report.contains("did you mean 'dooit-gruvbox'"), "{report}");
    assert!(report.contains("did you mean 'description'"), "{report}");
    assert!(
        report.contains("general.confirm_delete (line 3)"),
        "{report}"
    );
    assert!(report.contains("layout.todos (line 6)"), "{report}");
    assert!(report.contains("nonsense (line 7)"), "{report}");
    assert_eq!(
        config.settings(),
        Settings {
            confirm_delete: true,
            expand_workspaces: false,
            expand_todos: true,
        }
    );
    assert_eq!(config.todo_layout(), [crate::format::TodoColumn::Status]);
    assert_eq!(config.theme(), "dooit-nord");
}

#[test]
fn messages_read_like_python() {
    let (_, problems) =
        load("[general]\nconfirm_delete = \"yes\"\n[dashboard]\nalign = \"middle\"\n");
    assert_eq!(
        problems,
        [
            "general.confirm_delete (line 2): expected true or false, got 'yes'",
            "dashboard.align (line 4): unknown value 'middle', expected one of: left, center, right",
        ]
    );
}

#[test]
fn bad_values_are_each_reported_once() {
    let cases = [
        "keys = 1",
        "bar = 1",
        "[[bar]]\nwidth = 2",
        "[[bar]]\ntype = \"command\"",
        "[[bar]]\ntype = \"clock\"\nwidth = 0",
        "[[bar]]\ntype = \"spacer\"\nwidth = -1",
        "[[bar]]\ntype = \"clock\"\nnope = 1",
        "[keys]\n\"o\" = { run = \"a\", action = \"quit\" }",
        "[keys]\n\"o\" = { help = \"a\" }",
        "[keys]\n\"o\" = { action = \"quit\", nope = 1 }",
        "[keys]\n\"o\" = { action = 1 }",
        "[keys]\n\"o\" = { action = \"edit\", args = [1] }",
        "[keys]\n\"o\" = 5",
        "[keys]\n\"\" = \"quit\"",
        "[todo.urgency]\nicons = [\"a\"]",
        "[todo.status]\npending = { color = \"nocolor\" }",
        "[todo.description]\nformat = \"{nope}\"",
        "[todo.description]\nformat_with_children = \"{workspaces}\"",
        "[workspace.description]\nformat = \"{description} {workspaces}\"",
        "[appearance]\nunfocused_opacity = 200",
        "[appearance]\ncss = \"x\"",
        "[themes.x]\nprimary = \"red; }\"",
        "[themes.x]\nnot_a_color = \"#000000\"",
        "[themes.dooit-nord]\nprimary = \"#000000\"",
        "[themes.x]\nextends = \"y\"",
        "[themes.x]\nextends = \"x\"",
        "[dashboard]\nalign = \"middle\"",
        "[todo.due]\nformat = \"%d\"",
        "[layout]\ntodos = \"status\"",
        "[general]\nexpand_todos = 1",
    ];
    for text in cases {
        let (_, problems) = load(text);
        assert_eq!(problems.len(), 1, "{text}: {problems:?}");
    }
}

#[test]
fn good_values_give_no_problems() {
    let cases = [
        "[[bar]]\ntype = \"spacer\"\nwidth = 0",
        "[[bar]]\ntype = \"my_lua_widget\"\nanything = [1, 2]",
        "[[bar]]\ntype = \"mode\"\nmodes = { normal = { label = \"N\", bg = \"primary\" } }",
        "theme = \"x\"\n[themes.x]\nextends = \"dooit-gruvbox\"\nprimary = \"#FE8019\"\nsecondary = \"orange\"\nred = \"#f00\"",
        "[todo.due]\ndate_format = \"%b %d\"\ntime_format = \"%H:%M\"\ntoday = { text = \"Today\" }",
        "[todo.description]\nformat_with_children = \"{description} ({done}/{total}) {percent}%\"",
        "[workspace.description]\nformat_with_children = \"{description} {workspaces}\"",
        "[keys]\n\"o\" = { run = \"echo hi\", help = \"Hi\" }",
        "[keys]\n\"<ctrl+n>\" = { action = \"move_down\", help = \"Down\", group = \"Move\" }",
    ];
    for text in cases {
        let (_, problems) = load(text);
        assert!(problems.is_empty(), "{text}: {problems:?}");
    }
}

#[test]
fn problems_without_a_setting_of_their_own_still_have_a_line() {
    let (_, problems) = load(
        "[keys]\n\"\" = \"quit\"\n[themes.dooit-nord]\nprimary = \"#000000\"\n[[bar]]\ntype = \"spacer\"\n[[bar]]\ntype = 3\n",
    );
    assert_eq!(
        problems,
        [
            "keys (line 2): a key binding can't be empty",
            "themes.dooit-nord (line 3): is a built-in theme, pick another name",
            "bar[2] (line 7): widget 2 needs a 'type'",
        ]
    );
}

#[test]
fn counts_in_format_point_to_format_with_children() {
    let (config, problems) =
        load("[todo.description]\nformat = \"{description} ({done}/{total})\"\n");
    assert_eq!(
        problems,
        ["todo.description.format (line 2): {done} only works in format_with_children"]
    );
    assert_eq!(
        config
            .get(&["todo", "description", "format"])
            .unwrap()
            .as_str(),
        Some("{description}")
    );
}

#[test]
fn the_old_due_format_points_to_date_format() {
    let (_, problems) = load("[todo.due]\nformat = \"%d\"\n");
    assert_eq!(
        problems,
        ["todo.due.format (line 2): renamed to 'date_format' (`format` is always a template now)"]
    );
}

#[test]
fn one_bad_entry_keeps_the_rest_of_its_section() {
    let (config, problems) = load(
        "[general]\nconfirm_delete = 1\nexpand_todos = true\nnope = 2\nexpand_workspaces = true\n",
    );
    assert_eq!(problems.len(), 2, "{problems:?}");
    let settings = config.settings();
    assert!(settings.confirm_delete && settings.expand_todos && settings.expand_workspaces);
}

#[test]
fn layouts_drop_repeats_and_keep_the_default_when_empty() {
    let (config, problems) = load("[layout]\ntodos = [\"due\", \"due\", \"description\"]\n");
    assert!(problems.is_empty());
    use crate::format::TodoColumn::{Description, Due};
    assert_eq!(config.todo_layout(), [Due, Description]);

    let (config, problems) = load("[layout]\ntodos = []\n");
    assert!(problems.is_empty());
    assert_eq!(config.todo_layout(), DEFAULT_TODO_LAYOUT);

    let (config, problems) = load("[layout]\ntodos = [\"nope\"]\n");
    assert_eq!(problems.len(), 1);
    assert_eq!(config.todo_layout(), DEFAULT_TODO_LAYOUT);
}

#[test]
fn an_unknown_theme_falls_back_to_the_default() {
    let (config, problems) = load("theme = \"mine\"\n");
    assert_eq!(config.theme(), "dooit-nord");
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("theme (line 1): unknown value 'mine'"));

    let (config, problems) = load("theme = \"dooit-dracula\"\n");
    assert!(problems.is_empty());
    assert_eq!(config.theme(), "dooit-dracula");
}

// ---------------- keys ----------------

#[test]
fn user_keys_replace_defaults_key_by_key() {
    let (app, problems) = applied(
        "[keys]\n\"D\" = { action = \"add_sibling\", help = \"New\", group = \"Mine\" }\n\"xx\" = \"none\"\n\"j\" = \"move_up\"\n",
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(binding(&app, "xx"), None);
    let d = binding(&app, "D").unwrap();
    assert_eq!(d.help.as_deref(), Some("New"));
    assert_eq!(d.group.as_deref(), Some("Mine"));
    assert_eq!(binding(&app, "j").unwrap().action, "move_up");

    // a replaced default keeps its place, new keys go last
    let order: Vec<&str> = app.keys.bindings().map(|(k, _)| k).collect();
    assert_eq!(order[1], "j");
    assert_eq!(order.last(), Some(&"D"));
}

#[test]
fn a_rejected_binding_keeps_the_default() {
    let (app, problems) = applied(
        "[keys]\n\"j\" = \"move_dwn\"\n\"k\" = { action = \"quit\", args = [\"x\"] }\n\"i\" = { action = 5 }\n\"Q\" = \"nope\"\n",
    );
    let report = problems.join("\n");
    assert_eq!(problems.len(), 4, "{report}");
    assert!(
        report.contains("keys.j (line 2): unknown value 'move_dwn', did you mean 'move_down'?"),
        "{report}"
    );
    assert!(
        report.contains("keys.k (line 3): 'quit' takes no args, got 1"),
        "{report}"
    );
    assert!(
        report.contains("keys.i.action (line 4): expected text, got 5"),
        "{report}"
    );
    assert_eq!(binding(&app, "j").unwrap().action, "move_down");
    assert_eq!(binding(&app, "k").unwrap().action, "move_up");
    assert_eq!(binding(&app, "i").unwrap().action, "edit_description");
    assert_eq!(binding(&app, "Q"), None);
}

#[test]
fn actions_take_their_arguments() {
    let (app, problems) = applied(
        "[keys]\n\"E\" = { action = \"edit\", args = [\"effort\"] }\n\"N\" = { action = \"notify\", args = [\"hi\", \"warning\"] }\n\"F\" = { action = \"edit\" }\n\"G\" = { action = \"edit\", args = [\"dew\"] }\n",
    );
    let report = problems.join("\n");
    assert_eq!(problems.len(), 2, "{report}");
    assert!(
        report.contains("keys.F (line 4): 'edit' takes args = [column], got 0"),
        "{report}"
    );
    assert!(
        report.contains(
            "keys.G (line 5): column of 'edit': unknown value 'dew', did you mean 'due'?"
        ),
        "{report}"
    );
    assert_eq!(binding(&app, "E").unwrap().args, ["effort"]);
    assert_eq!(binding(&app, "N").unwrap().args, ["hi", "warning"]);
    assert_eq!(binding(&app, "F"), None);
}

#[test]
fn every_action_can_be_bound_by_name() {
    use crate::app::Values;
    for action in crate::app::ACTIONS {
        let args: Vec<String> = action
            .params
            .iter()
            .filter(|p| p.required)
            .map(|p| {
                let value = match p.values {
                    Values::Any => "x",
                    Values::OneOf(values) => values[0],
                    Values::Theme => "dooit-gruvbox",
                };
                format!("\"{value}\"")
            })
            .collect();
        let text = format!(
            "[keys]\n\"Q\" = {{ action = \"{}\", args = [{}] }}\n",
            action.name,
            args.join(", ")
        );
        let (app, problems) = applied(&text);
        assert!(problems.is_empty(), "{text}: {problems:?}");
        assert_eq!(binding(&app, "Q").unwrap().action, action.name);
    }
    // no_op is bindable too (the Python TOML loader rejected it)
    let (app, problems) = applied("[keys]\n\"j\" = \"no_op\"\n");
    assert!(problems.is_empty());
    assert_eq!(binding(&app, "j").unwrap().action, "no_op");
}

#[test]
fn general_and_layout_are_applied() {
    let (app, problems) = applied(
        "[general]\nconfirm_delete = false\nexpand_todos = true\nexpand_workspaces = true\n[layout]\ntodos = [\"effort\", \"recurrence\", \"description\"]\n",
    );
    assert!(problems.is_empty());
    use crate::format::TodoColumn::{Description, Effort, Recurrence};
    assert_eq!(app.todo_layout, [Effort, Recurrence, Description]);
    assert!(!app.settings.confirm_delete);
    assert!(app.settings.expand_todos && app.settings.expand_workspaces);
}

// ---------------- files ----------------

#[test]
fn dash_c_replaces_the_file_of_its_kind() {
    let dir = Path::new("/cfg");
    assert_eq!(
        files(dir, None),
        ConfigFiles {
            toml: dir.join("config.toml"),
            lua: dir.join("config.lua"),
        }
    );
    let other = Path::new("/x/other.toml");
    assert_eq!(files(dir, Some(other)).toml, other);
    assert_eq!(files(dir, Some(other)).lua, dir.join("config.lua"));
    let lua = Path::new("/x/mine.lua");
    assert_eq!(files(dir, Some(lua)).lua, lua);
    assert_eq!(files(dir, Some(lua)).toml, dir.join("config.toml"));
}

#[test]
fn a_file_is_read_with_its_name_in_the_title() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("other.toml");
    std::fs::write(&path, "theme = \"dooit-gruvbox\"\n[general]\nnope = 1\n").unwrap();
    let (config, problems) = super::load(&path);
    assert_eq!(config.theme(), "dooit-gruvbox");
    assert_eq!(problems.title(), "Problems in other.toml");
    assert_eq!(problems.messages.len(), 1);
}

#[test]
fn init_writes_the_starter_file_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("dooit");
    let target = init(&folder).unwrap();
    assert_eq!(target, folder.join("config.toml"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), TEMPLATE_TOML);

    std::fs::write(&target, "mine").unwrap();
    let error = init(&folder).unwrap_err();
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");
}

/// The starter file with every `# ` taken off, as a user uncommenting it all
/// would have it
fn uncommented_template() -> String {
    TEMPLATE_TOML
        .lines()
        .map(|l| l.strip_prefix("# ").unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_starter_file_loads_cleanly_commented_and_uncommented() {
    let uncommented = uncommented_template();
    // nothing is left commented out: only "##" explanations stay
    for line in uncommented.lines() {
        assert!(
            !line.starts_with('#') || line.starts_with("##"),
            "still commented: {line:?}"
        );
    }
    for text in [TEMPLATE_TOML, uncommented.as_str()] {
        let (_, problems) = applied(text);
        assert!(problems.is_empty(), "{problems:?}");
    }
}

#[test]
fn the_starter_file_shows_every_setting() {
    use schema::{BAR_COMMON, BAR_WIDGETS, MODES};
    use toml::Value;

    let table: Table = toml::from_str(&uncommented_template()).unwrap();
    let at = |path: &[&str]| -> Option<Value> {
        let mut value = Value::Table(table.clone());
        for key in path {
            value = value.get(key)?.clone();
        }
        Some(value)
    };
    // workspaces are never completed, so these do nothing there (the docs
    // say so)
    let pointless = [
        ["workspace", "description", "strike_completed"],
        ["workspace", "description", "dim_completed"],
    ];
    for setting in schema::settings() {
        let path = &setting.path;
        if pointless.iter().any(|p| p == path.as_slice()) {
            continue;
        }
        // a styled entry's parts are explained once, at the top
        let shown = if setting.in_entry {
            &path[..path.len() - 1]
        } else {
            &path[..]
        };
        assert!(at(shown).is_some(), "{} isn't shown", shown.join("."));
    }

    let bar = at(&["bar"]).unwrap();
    let entries = bar.as_array().unwrap();
    for (kind, fields) in BAR_WIDGETS {
        let entry = entries
            .iter()
            .find(|e| e.get("type").and_then(Value::as_str) == Some(kind))
            .unwrap_or_else(|| panic!("no {kind} widget"));
        for (field, _) in *fields {
            assert!(entry.get(field).is_some(), "{kind} widget without {field}");
        }
        if *kind == "mode" {
            for mode in MODES {
                assert!(entry["modes"].get(mode).is_some(), "modes.{mode}");
            }
        }
    }
    for common in BAR_COMMON {
        assert!(
            entries.iter().any(|e| e.get(common).is_some()),
            "no widget shows {common}"
        );
    }

    let keys = at(&["keys"]).unwrap();
    let bindings: Vec<&Value> = keys.as_table().unwrap().values().collect();
    assert!(bindings.iter().any(|b| b.as_str() == Some(keys::UNBIND)));
    for field in ["action", "args", "help", "group", "run"] {
        assert!(
            bindings.iter().any(|b| b.get(field).is_some()),
            "no key shows {field}"
        );
    }
    for action in crate::app::ACTIONS {
        assert!(
            TEMPLATE_TOML.contains(action.name),
            "the action list leaves out {}",
            action.name
        );
    }
    let themes = at(&["themes"]).unwrap();
    assert!(
        themes
            .as_table()
            .unwrap()
            .values()
            .any(|t| t.get("extends").is_some())
    );
}

#[test]
fn default_column_formats_match_the_built_in_values() {
    assert_eq!(defaults().formats(), crate::format::Formats::default());
}

#[test]
fn column_options_are_read() {
    use crate::format::Children;
    let (app, problems) = applied(
        r#"
[todo.due]
casual = true
today = { text = "Today", color = "red" }
[todo.due.icons]
pending = { text = "P " }
[todo.effort]
icon = "E"
style_icon_only = true
[todo.description]
tag_format = "[bold]#[/]{}"
highlight_links = "primary"
dim_completed = true
format_with_children = "{description} [green]{percent}%[/]"
[workspace.description]
children = "workspaces"
format_with_children = "{description}[primary] ({workspaces})[/]"
"#,
    );
    assert!(problems.is_empty(), "{problems:?}");
    let formats = &app.formats;
    assert!(formats.due.casual);
    let today = formats.due.today.as_ref().unwrap();
    assert_eq!(today.text.as_deref(), Some("Today"));
    assert_eq!(today.style.fg.as_deref(), Some("red"));
    // the colour comes from the defaults
    assert_eq!(formats.due.icons.pending.text, "P ");
    assert_eq!(
        formats.due.icons.pending.style.fg.as_deref(),
        Some("yellow")
    );
    assert_eq!(formats.due.icons.overdue.text, "");
    assert!(formats.effort.style_icon_only);
    assert!(formats.effort.show_zero);
    assert_eq!(formats.todo_description.tag_format.text(), "#{}");
    assert_eq!(
        formats.todo_description.highlight_links.as_deref(),
        Some("primary")
    );
    assert!(formats.todo_description.dim_completed);
    assert!(!formats.todo_description.strike_completed);
    assert_eq!(formats.workspace_description.children, Children::Workspaces);
    assert_eq!(formats.todo_description.children, Children::Any);
}

#[test]
fn column_option_mistakes_are_reported_with_suggestions() {
    let (config, problems) = load(
        r#"[todo.due]
casul = true
date_format = "%Q"
[todo.due.icons]
done = { text = "x" }
[todo.effort]
style_icon = true
[todo.description]
format = "[gren]{description}[/]"
format_with_children = "{description} {workspaces}"
tag_format = "{tag}"
highlight_links = "primry"
[workspace.description]
children = "workspace"
format_with_children = "{description}[/]"
"#,
    );
    assert_eq!(
        problems,
        [
            "todo.due.casul (line 2): unknown setting 'casul', did you mean 'casual'?",
            "todo.due.date_format (line 3): expected a strftime pattern like '%Y-%m-%d', got '%Q'",
            "todo.due.icons.done (line 5): unknown setting 'done', expected one of: pending, completed, overdue",
            "todo.effort.style_icon (line 7): unknown setting 'style_icon', did you mean 'style_icon_only'?",
            "todo.description.format (line 9): '[gren]': unknown color or style 'gren', did you mean 'green'?",
            "todo.description.format_with_children (line 10): {workspaces} only works in [workspace.description]",
            "todo.description.tag_format (line 11): unknown placeholder '{tag}', expected one of: {}",
            "todo.description.highlight_links (line 12): unknown color 'primry', did you mean 'primary'?",
            "workspace.description.children (line 14): unknown value 'workspace', did you mean 'workspaces'?",
            "workspace.description.format_with_children (line 15): '[/]' has no open tag to close",
        ]
    );
    // each bad value keeps its default
    let formats = config.formats();
    assert_eq!(formats, crate::format::Formats::default());
}

#[test]
fn template_markup_and_placeholders_pass_when_right() {
    let cases = [
        "[todo.description]\nformat = \"[bold primary]{description}[/]\"",
        "[todo.description]\nformat = '\\[x] {description}'",
        "[todo.description]\ntag_format = \"[on red]{}[/]\"",
        "[workspace.description]\nformat_with_children = \"{description}[#88C0D0 italic] ({workspaces})[/]\"",
        "[todo.due]\ntime_format = \"\"\ndate_format = \"%-d %b\"",
    ];
    for text in cases {
        let (_, problems) = load(text);
        assert!(problems.is_empty(), "{text}: {problems:?}");
    }
}

// ---------------- bar ----------------

#[test]
fn every_widget_type_loads() {
    let text = r#"
[[bar]]
type = "mode"
format = "[bold]{}[/]"
modes = { normal = { label = "NOR" }, insert = { label = "INS", bg = "green" } }
[[bar]]
type = "spacer"
width = 2
[[bar]]
type = "clock"
time_format = "%H:%M"
[[bar]]
type = "date"
date_format = "%d %b"
[[bar]]
type = "user"
[[bar]]
type = "workspace"
no_workspace_text = "[dim]none[/]"
[[bar]]
type = "text"
text = "[red]hi[/]"
[[bar]]
type = "platform"
icon = false
[[bar]]
type = "ticker"
resume_key = "<ctrl+t>"
stop_key = "T"
default_text = "idle"
paused_text = "paused"
[[bar]]
type = "status_icons"
completed_icon = "c"
pending_icon = "p"
overdue_icon = "o"
[[bar]]
type = "workspace_progress"
format = " {}% "
[[bar]]
type = "powerline"
glyph = "left_rounded"
color = "primary"
[[bar]]
type = "command"
run = "echo hi"
every = 3
"#;
    let (app, problems) = applied(text);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(app.bar.len(), 13);
    assert_eq!(
        binding(&app, "<ctrl+t>"),
        Some(&Binding::action("ticker_resume"))
    );
    assert_eq!(binding(&app, "T"), Some(&Binding::action("ticker_stop")));
}

#[test]
fn widget_types_and_glyphs_match_the_schema() {
    let names: Vec<&str> = schema::BAR_WIDGETS.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, crate::bar::WIDGET_TYPES);
    let glyphs: Vec<&str> = crate::bar::POWERLINE_GLYPHS
        .iter()
        .map(|(n, _)| *n)
        .collect();
    assert_eq!(glyphs, schema::POWERLINE_GLYPH_NAMES);
}

#[test]
fn the_default_bar_matches_default_toml() {
    let (app, problems) = applied("");
    assert!(problems.is_empty());
    assert_eq!(app.bar, crate::bar::default_bar());
    assert_eq!(App::new(Store::open_in_memory().unwrap()).bar, app.bar);
}

#[test]
fn an_empty_bar_falls_back_to_the_default() {
    for text in [
        "bar = []",
        "[[bar]]\ntype = \"powerline\"",
        "[[bar]]\ntype = \"nope\"",
    ] {
        let (app, _) = applied(text);
        assert_eq!(app.bar, crate::bar::default_bar(), "{text}");
    }
}

#[test]
fn bar_mistakes_are_reported_and_skipped() {
    let (app, problems) = applied(
        "[[bar]]\ntype = \"clok\"\n[[bar]]\ntype = \"user\"\n[[bar]]\ntype = \"powerline\"\nglyph = \"right_arow\"\n[[bar]]\ntype = \"clock\"\nformat = \"%H:%M\"\n[[bar]]\ntype = \"text\"\ntext = \"[gren]x[/]\"\n",
    );
    assert_eq!(
        problems,
        [
            "bar[3].glyph (line 7): unknown value 'right_arow', did you mean 'right_arrow'?",
            "bar[4].format (line 10): is the text around the time, with {} for it; put strftime patterns in 'time_format'",
            "bar[5].text (line 13): '[gren]': unknown color or style 'gren', did you mean 'green'?",
            // found when the bar is built, after the file is checked
            "bar[1].type (line 2): unknown value 'clok', did you mean 'clock'?",
        ]
    );
    // the clock keeps its default format, the text widget its (empty) text
    assert_eq!(app.bar.len(), 3);
}

#[test]
fn bar_problems_are_reported_once() {
    let cases = [
        "[[bar]]\ntype = \"spacer\"\nformat = \"{x}\"",
        "[[bar]]\ntype = \"date\"\nformat = \"%d\"",
        "[[bar]]\ntype = \"mode\"\nmodes = { date = { label = \"D\" } }",
        "[[bar]]\ntype = \"ticker\"\nresume_key = 1",
        "[[bar]]\ntype = \"platform\"\nicon = \"yes\"",
        "[[bar]]\ntype = \"powerline\"\nglyph = \"x\"",
        "[[bar]]\ntype = \"powerline\"",
        "[[bar]]\ntype = \"workspace\"\ntext = \"x\"",
    ];
    for text in cases {
        let (_, problems) = load(text);
        assert_eq!(problems.len(), 1, "{text}: {problems:?}");
    }
}

#[test]
fn ticker_keys_never_replace_other_bindings() {
    let (app, problems) = applied(
        "[keys]\n\"S\" = \"quit\"\n[[bar]]\ntype = \"ticker\"\n[[bar]]\ntype = \"ticker\"\nresume_key = \"g\"\nstop_key = \"\"\n",
    );
    assert_eq!(
        problems,
        [
            "bar[1].stop_key (line 3): 'S' clashes with the key 'S' (quit), so the ticker doesn't use it; pick another key, or unbind 'S' in [keys]",
            "bar[2].resume_key (line 7): 'g' clashes with the key 'gg' (go_to_top), so the ticker doesn't use it; pick another key, or unbind 'gg' in [keys]",
        ]
    );
    assert_eq!(binding(&app, "s"), Some(&Binding::action("ticker_resume")));
    assert_eq!(binding(&app, "S"), Some(&Binding::action("quit")));

    // freed in [keys], the key is the ticker's
    let (app, problems) =
        applied("[keys]\n\"gg\" = \"none\"\n[[bar]]\ntype = \"ticker\"\nresume_key = \"g\"\n");
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(binding(&app, "g"), Some(&Binding::action("ticker_resume")));
}

#[test]
fn command_every_is_a_whole_number_of_seconds() {
    for every in ["0", "-1", "0.5", "\"5\""] {
        let text = format!("[[bar]]\ntype = \"command\"\nrun = \"echo hi\"\nevery = {every}");
        let (_, problems) = load(&text);
        assert_eq!(problems.len(), 1, "{every}: {problems:?}");
        assert!(
            problems[0].starts_with("bar[1].every (line 4)"),
            "{problems:?}"
        );
    }
}

#[test]
fn run_keys_bind_the_run_action() {
    let (app, problems) = applied("[keys]\n\"o\" = { run = \"echo hi\", group = \"Shell\" }");
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        binding(&app, "o"),
        Some(&Binding {
            action: crate::app::RUN_ACTION.into(),
            args: vec!["echo hi".into()],
            help: Some("echo hi".into()),
            group: Some("Shell".into()),
        })
    );
    // `run` is only for `run = "..."`
    let (_, problems) = applied("[keys]\n\"o\" = { action = \"run\", args = [\"x\"] }");
    assert_eq!(problems.len(), 1, "{problems:?}");
}
