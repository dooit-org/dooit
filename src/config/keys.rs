//! `[keys]`: what each key sequence runs
//!
//! An entry is an action name, `"none"` (removes a default binding), or a
//! table with `action` (or `run`, a shell command), `args`, `help` and
//! `group`. Checking happens in two steps: the shape here while validating,
//! the action name and its arguments when binding (`bind`), since actions
//! defined in `config.lua` only exist by then.
//!
//! A rejected entry is left out, so the key keeps its default binding.

use toml::de::DeValue;
use toml::{Spanned, Table, Value};

use super::problems::Problems;
use super::schema::{describe, mistyped, text, with};
use crate::app::{ACTIONS, RUN_ACTION, find_action};
use crate::keys::{Binding, KeyMap};

/// The action name that removes a binding
pub const UNBIND: &str = "none";

/// One `[keys]` entry, after checking its shape
#[derive(Clone, Debug, PartialEq)]
pub struct KeyEntry {
    /// The sequence as written (`gg`, `<ctrl+s>`)
    pub sequence: String,
    pub binding: KeyBinding,
}

#[derive(Clone, Debug, PartialEq)]
pub enum KeyBinding {
    /// `"none"`: the key does nothing
    Unbind,
    /// An action by name, not yet checked against the known actions
    Action(Binding),
    /// A shell command, bound as `RUN_ACTION` with the command as its
    /// argument
    Run {
        command: String,
        help: Option<String>,
        group: Option<String>,
    },
}

const FIELDS: &[&str] = &["action", "run", "args", "help", "group"];

/// The schema check for `[keys]`: each entry on its own
pub fn check(value: &Spanned<DeValue>, path: &[String], problems: &mut Problems) -> Option<Value> {
    let DeValue::Table(table) = value.get_ref() else {
        return mistyped(value, "a table", path, problems);
    };
    let mut result = Table::new();
    for (key, item) in table {
        let sequence = key.get_ref().as_ref();
        let key_path = with(path, sequence);
        problems.record(&key_path, &key.span());
        if sequence.is_empty() {
            let line = problems.line(&key_path);
            problems.add_at(path, line, "a key binding can't be empty");
            continue;
        }
        if let Some(binding) = check_binding(item, &key_path, problems) {
            result.insert(sequence.to_string(), Value::Table(binding));
        }
    }
    Some(Value::Table(result))
}

/// One binding as a table; a string is short for `{ action = "..." }`
fn check_binding(
    value: &Spanned<DeValue>,
    path: &[String],
    problems: &mut Problems,
) -> Option<Table> {
    let table = match value.get_ref() {
        DeValue::String(action) => {
            let mut table = Table::new();
            table.insert("action".into(), Value::String(action.to_string()));
            return Some(table);
        }
        DeValue::Table(table) => table,
        other => {
            let message = format!(
                "expected an action name or a table, got {}",
                describe(other)
            );
            problems.add(path, message);
            return None;
        }
    };

    let mut binding = Table::new();
    let mut ok = true;
    for (key, field) in table {
        let name = key.get_ref().as_ref();
        let field_path = with(path, name);
        problems.record(&field_path, &key.span());
        let value = match name {
            "action" | "run" | "help" | "group" => {
                text(field, &field_path, problems).map(Value::String)
            }
            "args" => args(field, &field_path, problems),
            _ => {
                problems.unknown_setting(&field_path, name, FIELDS.iter().copied());
                None
            }
        };
        match value {
            Some(value) => {
                binding.insert(name.to_string(), value);
            }
            None => ok = false,
        }
    }
    let has = |name: &str| table.iter().any(|(k, _)| k.get_ref() == name);
    if has("action") == has("run") {
        problems.add(path, "needs exactly one of 'action' or 'run'");
        ok = false;
    }
    ok.then_some(binding)
}

/// `args`: a list of text
fn args(value: &Spanned<DeValue>, path: &[String], problems: &mut Problems) -> Option<Value> {
    let DeValue::Array(items) = value.get_ref() else {
        return mistyped(value, "a list", path, problems);
    };
    let checked: Vec<Option<Value>> = items
        .iter()
        .map(|item| text(item, path, problems).map(Value::String))
        .collect();
    checked
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .map(Value::Array)
}

/// Typed entries from a checked `[keys]` table, in file order
pub fn entries(table: &Table) -> Vec<KeyEntry> {
    table
        .iter()
        .filter_map(|(sequence, binding)| {
            let binding = binding.as_table()?;
            let field = |name: &str| binding.get(name).and_then(Value::as_str).map(String::from);
            let binding = match (field("action"), field("run")) {
                (Some(action), _) if action == UNBIND => KeyBinding::Unbind,
                (Some(action), _) => KeyBinding::Action(Binding {
                    action,
                    args: binding
                        .get("args")
                        .and_then(Value::as_array)
                        .map(|args| {
                            args.iter()
                                .filter_map(|a| a.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default(),
                    help: field("help"),
                    group: field("group"),
                }),
                (None, Some(command)) => KeyBinding::Run {
                    command,
                    help: field("help"),
                    group: field("group"),
                },
                (None, None) => return None,
            };
            Some(KeyEntry {
                sequence: sequence.clone(),
                binding,
            })
        })
        .collect()
}

/// Binds entries in order (defaults first, then the user's)
///
/// An unknown action or wrong arguments are reported and the entry skipped,
/// so the key keeps whatever was bound before: its default. `themes` are
/// the theme names `set_theme` can take; `lua_actions` the actions
/// `config.lua` defined, which take any arguments.
pub fn bind(
    keymap: &mut KeyMap,
    entries: &[KeyEntry],
    themes: &[&str],
    lua_actions: &[&str],
    problems: &mut Problems,
) {
    for entry in entries {
        let path = vec!["keys".to_string(), entry.sequence.clone()];
        match &entry.binding {
            KeyBinding::Unbind => keymap.unbind(&entry.sequence),
            KeyBinding::Action(binding) if lua_actions.contains(&binding.action.as_str()) => {
                keymap.bind(&entry.sequence, binding.clone());
            }
            KeyBinding::Action(binding) => match find_action(&binding.action) {
                None => {
                    let valid = ACTIONS.iter().map(|a| a.name);
                    let valid = valid.chain(lua_actions.iter().copied()).chain([UNBIND]);
                    problems.unknown(&path, &binding.action, valid.collect::<Vec<_>>());
                }
                Some(action) => match action.check_args(&binding.args, themes) {
                    Ok(()) => keymap.bind(&entry.sequence, binding.clone()),
                    Err(message) => problems.add(&path, message),
                },
            },
            // the help screen shows the command when there's no help text
            KeyBinding::Run {
                command,
                help,
                group,
            } => keymap.bind(
                &entry.sequence,
                Binding {
                    action: RUN_ACTION.to_string(),
                    args: vec![command.clone()],
                    help: Some(help.clone().unwrap_or_else(|| command.clone())),
                    group: group.clone(),
                },
            ),
        }
    }
}
