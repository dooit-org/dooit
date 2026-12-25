//! Loading `config.toml`: defaults, merging, every mistake reported once
//! with its setting keeping its default, keys, the bar, the starter file

use super::*;
use crate::app::App;
use crate::bar::widget_types;
use crate::format::TodoColumn;
use crate::keys::Binding;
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
    let (config, problems) = load("");
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(&config, defaults());
    assert_eq!(
        config.keys["xx"],
        KeyBinding::Action(Binding::action("remove_node"))
    );
    let bar: Vec<&str> = config.bar.iter().flat_map(|w| w.kind.as_deref()).collect();
    assert_eq!(bar, ["mode", "spacer", "clock", "spacer", "user"]);
    assert!(config.bar.iter().all(|w| w.widget.is_some()));
    assert_eq!(&*config.todo.due.date_format, "%Y-%m-%d");
    assert_eq!(config.theme, "dooit-nord");
    use TodoColumn::*;
    assert_eq!(config.todo_layout(), [Status, Description, Due, Urgency]);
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
    assert_eq!(app.bar, fresh.bar);
}

#[test]
fn a_missing_file_is_not_a_problem() {
    let dir = tempfile::tempdir().unwrap();
    let (config, problems) = super::load(&dir.path().join("nope.toml"));
    assert!(problems.is_empty());
    assert_eq!(&config, defaults());
}

#[test]
fn only_differences_are_needed() {
    let (config, problems) =
        load("[keys]\n\"D\" = \"remove_node\"\n[todo.status]\noverdue = {text=\"?\"}\n");
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        config.user_keys["D"],
        KeyBinding::Action(Binding::action("remove_node"))
    );
    assert_eq!(
        config.keys["j"],
        KeyBinding::Action(Binding::action("move_down"))
    );
    let overdue = &config.todo.status.overdue;
    assert_eq!(overdue.text.as_deref(), Some("?"));
    assert_eq!(overdue.color.as_deref(), Some("red"));
    assert_eq!(overdue.bold, Some(true));
}

#[test]
fn a_syntax_error_gives_the_line_and_uses_the_defaults() {
    let (config, problems) = load("theme = \"dooit-gruvbox\"\n[keys\n");
    assert_eq!(config.theme, "dooit-nord");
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
    assert!(
        report.contains("layout.todos[2] (line 6): unknown variant `descripton`"),
        "{report}"
    );
    assert!(
        report.contains("general.confirm_delete (line 3)"),
        "{report}"
    );
    assert!(report.contains("nonsense (line 7)"), "{report}");
    assert!(config.general.confirm_delete && config.general.expand_todos);
    assert_eq!(config.todo_layout(), defaults().todo_layout());
    assert_eq!(config.theme, "dooit-nord");
}

#[test]
fn messages_are_serdes() {
    let (_, problems) =
        load("[general]\nconfirm_delete = \"yes\"\n[dashboard]\nalign = \"middle\"\ncolr = 1\n");
    assert_eq!(
        problems,
        [
            "general.confirm_delete (line 2): invalid type: string \"yes\", expected a boolean",
            "dashboard.align (line 4): unknown variant `middle`, expected one of `left`, `center`, `right`",
            "dashboard.colr (line 5): unknown field `colr`, expected one of `lines`, `align`, `date_format`",
        ]
    );
}

#[test]
fn bad_values_are_each_reported_once() {
    let cases = [
        "keys = 1",
        "bar = 1",
        "bar = [1]",
        "[[bar]]\nwidth = 2",
        "[[bar]]\ntype = \"command\"",
        "[[bar]]\ntype = \"spacer\"\nwidth = -1",
        "[[bar]]\ntype = \"clock\"\nnope = 1",
        "[keys]\n\"o\" = { run = \"a\", action = \"quit\" }",
        "[keys]\n\"o\" = { help = \"a\" }",
        "[keys]\n\"o\" = { action = \"quit\", nope = 1 }",
        "[keys]\n\"o\" = { action = 1 }",
        "[keys]\n\"o\" = { action = \"edit\", args = [1] }",
        "[keys]\n\"o\" = 5",
        "[todo.urgency]\nicons = [\"a\"]",
        "[todo.urgency]\ncolors = [\"red\", \"nocolor\", \"red\", \"red\"]",
        "[todo.status]\npending = { color = \"nocolor\" }",
        "[todo.description]\nformat = \"{nope}\"",
        "[todo.description]\nformat = \"{description} {done}\"",
        "[workspace.description]\nformat = \"{description} {workspaces}\"",
        "[appearance]\nunfocused_opacity = 200",
        "[appearance]\ncss = \"x\"",
        "[themes.x]\nprimary = \"red; }\"",
        "[themes.x]\nnot_a_color = \"#000000\"",
        "[themes.x]\nprimary = 1",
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
    // found when keys are bound
    for text in ["[keys]\n\"\" = \"quit\"", "[keys]\n\"o\" = \"nope\""] {
        let (_, problems) = applied(text);
        assert_eq!(problems.len(), 1, "{text}: {problems:?}");
    }
}

#[test]
fn good_values_give_no_problems() {
    let cases = [
        "[[bar]]\ntype = \"spacer\"\nwidth = 0",
        "[[bar]]\ntype = \"clock\"\nwidth = 0",
        "[[bar]]\ntype = \"my_lua_widget\"\nanything = [1, 2]",
        "[[bar]]\ntype = \"mode\"\nmodes = { normal = { label = \"N\", bg = \"primary\" } }",
        "theme = \"x\"\n[themes.x]\nextends = \"dooit-gruvbox\"\nprimary = \"#FE8019\"\nsecondary = \"orange\"\nred = \"#f00\"",
        "[todo.due]\ndate_format = \"%b %d\"\ntime_format = \"%H:%M\"\ntoday = { text = \"Today\" }",
        "[todo.description]\nformat_with_children = \"{description} ({done}/{total}) {percent}%\"",
        "[workspace.description]\nformat_with_children = \"{description} {workspaces}\"",
        "[keys]\n\"o\" = { run = \"echo hi\", help = \"Hi\" }",
        "[keys]\n\"<ctrl+n>\" = { action = \"move_down\", help = \"Down\", group = \"Move\" }",
        "[appearance]\nborder = \"heavy\"\nfocused_border = \"hidden\"",
    ];
    for text in cases {
        let (_, problems) = load(text);
        assert!(problems.is_empty(), "{text}: {problems:?}");
    }
}

#[test]
fn problems_without_a_setting_of_their_own_still_have_a_line() {
    let (_, problems) = applied(
        "[keys]\n\"\" = \"quit\"\n[themes.dooit-nord]\nprimary = \"#000000\"\n[[bar]]\ntype = \"spacer\"\n[[bar]]\nwidth = 3\n",
    );
    assert_eq!(
        problems,
        [
            "keys. (line 2): a key binding can't be empty",
            "themes.dooit-nord (line 3): is a built-in theme, pick another name",
            "bar[2] (line 7): needs a 'type'",
        ]
    );
}

#[test]
fn templates_take_only_their_placeholders() {
    let (config, problems) = load(
        "[todo.description]\nformat = \"{description} ({done}/{total})\"\ntag_format = \"{tag}\"\n",
    );
    assert_eq!(
        problems,
        [
            "todo.description.format (line 2): unknown placeholder {done}, expected {description}; \
             unknown placeholder {total}, expected {description}",
            "todo.description.tag_format (line 3): unknown placeholder {tag}, expected {}",
        ]
    );
    assert_eq!(config.todo.description.format.text(), "{description}");
}

#[test]
fn one_bad_entry_keeps_the_rest_of_its_section() {
    let (config, problems) = load(
        "[general]\nconfirm_delete = 1\nexpand_todos = true\nnope = 2\nexpand_workspaces = true\n",
    );
    assert_eq!(problems.len(), 2, "{problems:?}");
    let settings = config.general;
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
    assert_eq!(config.todo_layout(), defaults().todo_layout());

    let (config, problems) = load("[layout]\ntodos = [\"nope\"]\n");
    assert_eq!(problems.len(), 1);
    assert_eq!(config.todo_layout(), defaults().todo_layout());
}

#[test]
fn an_unknown_theme_falls_back_to_the_default() {
    let (config, problems) = load("theme = \"mine\"\n");
    assert_eq!(config.theme, "dooit-nord");
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("theme (line 1): unknown value 'mine'"));

    let (config, problems) = load("theme = \"dooit-dracula\"\n");
    assert!(problems.is_empty());
    assert_eq!(config.theme, "dooit-dracula");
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
        report.contains("keys.i.action (line 4): invalid type: integer `5`, expected a string"),
        "{report}"
    );
    assert_eq!(binding(&app, "j").unwrap().action, "move_down");
    assert_eq!(binding(&app, "k").unwrap().action, "move_up");
    assert_eq!(binding(&app, "i").unwrap().action, "edit_description");
    assert_eq!(binding(&app, "Q"), None);
}

#[test]
fn a_binding_needs_an_action_or_a_command() {
    let (_, problems) = load("[keys]\n\"o\" = { help = \"a\" }\n\"p\" = 5\n");
    assert_eq!(
        problems,
        [
            "keys.o (line 2): needs exactly one of 'action' or 'run'",
            "keys.p (line 3): invalid type: integer `5`, expected an action name or a table",
        ]
    );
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
    assert_eq!(config.theme, "dooit-gruvbox");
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

/// Every setting's path in a table (`todo.due.casual`); a list of tables
/// gives its tables' settings once each (`bar.type`)
fn settings(table: &Table, path: &str, out: &mut Vec<String>) {
    for (key, value) in table {
        let path = if path.is_empty() {
            key.clone()
        } else {
            format!("{path}.{key}")
        };
        match value {
            Value::Table(inner) => settings(inner, &path, out),
            Value::Array(items) if items.iter().all(Value::is_table) && !items.is_empty() => {
                for item in items {
                    settings(item.as_table().unwrap(), &path, out);
                }
            }
            _ => out.push(path),
        }
    }
}

#[test]
fn the_starter_file_shows_every_setting() {
    // with no mistakes in it (deny_unknown_fields), every setting it shows
    // exists; here: it leaves none of the defaults' out, nor a widget type
    let template: Table = toml::from_str(&uncommented_template()).unwrap();
    let mut shown = Vec::new();
    settings(&template, "", &mut shown);
    let mut defaults = Vec::new();
    settings(&DEFAULT_TOML.parse().unwrap(), "", &mut defaults);
    for setting in defaults {
        let in_keys = setting.starts_with("keys.");
        assert!(in_keys || shown.contains(&setting), "{setting} isn't shown");
    }

    let bar = template["bar"].as_array().unwrap();
    for kind in widget_types() {
        assert!(
            bar.iter()
                .any(|e| e.get("type").and_then(Value::as_str) == Some(kind)),
            "no {kind} widget"
        );
    }
    for mode in <crate::app::Mode as strum::VariantNames>::VARIANTS {
        assert!(shown.contains(&format!("bar.modes.{}.label", mode.to_lowercase())));
    }

    let keys = template["keys"].as_table().unwrap();
    let bindings: Vec<&Value> = keys.values().collect();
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
    let themes = template["themes"].as_table().unwrap();
    assert!(themes.values().any(|t| t.get("extends").is_some()));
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
    let todo = &app.formats.todo;
    assert!(todo.due.casual);
    let today = todo.due.today.as_ref().unwrap();
    assert_eq!(today.text.as_deref(), Some("Today"));
    assert_eq!(today.color.as_deref(), Some("red"));
    // the colour comes from the defaults
    assert_eq!(todo.due.icons.pending.text.as_deref(), Some("P "));
    assert_eq!(todo.due.icons.pending.color.as_deref(), Some("yellow"));
    assert_eq!(todo.due.icons.overdue.text.as_deref(), Some(""));
    assert!(todo.effort.style_icon_only);
    assert!(todo.effort.show_zero);
    assert_eq!(todo.description.tag_format.text(), "#{}");
    assert_eq!(todo.description.highlight_links.as_deref(), Some("primary"));
    assert!(todo.description.dim_completed);
    assert!(!todo.description.strike_completed);
    let workspace = &app.formats.workspace.description;
    assert_eq!(workspace.children, Children::Workspaces);
    assert_eq!(todo.description.children, Children::Any);
}

#[test]
fn column_option_mistakes_are_reported_and_keep_their_defaults() {
    let (config, problems) = load(
        r#"[todo.due]
casul = true
date_format = "%Q"
[todo.due.icons]
done = { text = "x" }
[todo.description]
format = "[gren]{description}[/]"
highlight_links = "primry"
[workspace.description]
children = "workspace"
format_with_children = "{description}[/]"
"#,
    );
    assert_eq!(
        problems,
        [
            "todo.due.casul (line 2): unknown field `casul`, expected one of `date_format`, \
             `time_format`, `casual`, `today`, `icons`, `color`, `bg`, `bold`",
            "todo.due.date_format (line 3): expected a strftime pattern like '%Y-%m-%d', got '%Q'",
            "todo.due.icons.done (line 5): unknown field `done`, expected one of `pending`, \
             `completed`, `overdue`",
            "todo.description.format (line 7): '[gren]': unknown color or style 'gren', did \
             you mean 'green'?",
            "todo.description.highlight_links (line 8): expected a theme color name or a color \
             like '#88C0D0', got 'primry'",
            "workspace.description.children (line 10): unknown variant `workspace`, expected \
             one of `any`, `todos`, `workspaces`",
            "workspace.description.format_with_children (line 11): '[/]' has no open tag to close",
        ]
    );
    assert_eq!(config.formats(), defaults().formats());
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
    assert_eq!(app.bar.len(), widget_types().count());
    assert_eq!(
        binding(&app, "<ctrl+t>"),
        Some(&Binding::action("ticker_resume"))
    );
    assert_eq!(binding(&app, "T"), Some(&Binding::action("ticker_stop")));
}

#[test]
fn an_empty_bar_falls_back_to_the_default() {
    let fresh = App::new(Store::open_in_memory().unwrap());
    for text in [
        "bar = []",
        "[[bar]]\ntype = \"powerline\"",
        "[[bar]]\ntype = \"nope\"",
    ] {
        let (app, _) = applied(text);
        assert_eq!(app.bar, fresh.bar, "{text}");
    }
}

#[test]
fn bar_mistakes_are_reported_and_skipped() {
    let (app, problems) = applied(
        "[[bar]]\ntype = \"clok\"\n[[bar]]\ntype = \"user\"\n[[bar]]\ntype = \"powerline\"\nglyph = \"right_arow\"\n[[bar]]\ntype = \"clock\"\ntime_format = \"%Q\"\n[[bar]]\ntype = \"text\"\ntext = \"[gren]x[/]\"\n",
    );
    assert_eq!(
        problems,
        [
            // found when the bar is built, after config.lua
            "bar[1].type (line 2): unknown value 'clok', did you mean 'clock'?",
            "bar[3].glyph (line 7): unknown variant `right_arow`, expected one of \
             `lower_left_triangle`, `lower_right_triangle`, `upper_left_triangle`, \
             `upper_right_triangle`, `right_arrow`, `left_arrow`, `right_rounded`, \
             `left_rounded`, `left_ice`, `right_ice`, `left_flame`, `right_flame`",
            "bar[4].time_format (line 10): expected a strftime pattern like '%Y-%m-%d', got '%Q'",
            "bar[5].text (line 13): '[gren]': unknown color or style 'gren', did you mean 'green'?",
        ]
    );
    // the clock keeps its default format, the text widget its (empty) text
    assert_eq!(app.bar.len(), 3);
}

#[test]
fn bar_problems_are_reported_once() {
    let cases = [
        "[[bar]]\ntype = \"spacer\"\nformat = \"{x}\"",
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
