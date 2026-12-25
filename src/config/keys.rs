//! `[keys]`: what each key sequence runs
//!
//! An entry is an action name, `"none"` (removes a default binding), or a
//! table with `action` (or `run`, a shell command), `args`, `help` and
//! `group`. serde reads the shape; the action name and its arguments are
//! checked when binding (`bind`), since actions defined in `config.lua` only
//! exist by then. A rejected entry is left out, so the key keeps its default
//! binding.

use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use super::problems::{Problems, unknown_message};
use crate::app::{ACTIONS, RUN_ACTION, find_action};
use crate::keys::{Binding, KeyMap};

/// The action name that removes a binding
pub const UNBIND: &str = "none";

/// One `[keys]` entry
#[derive(Clone, Debug, PartialEq)]
pub enum KeyBinding {
    /// `"none"`: the key does nothing
    Unbind,
    /// An action by name, not yet checked against the known actions
    Action(Binding),
    /// A shell command (`run = "..."`), bound as `RUN_ACTION`
    Run(Binding),
}

/// A binding written as a table
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    action: Option<String>,
    run: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    help: Option<String>,
    group: Option<String>,
}

impl TryFrom<Entry> for KeyBinding {
    type Error = &'static str;
    fn try_from(entry: Entry) -> Result<Self, Self::Error> {
        let Entry {
            args, help, group, ..
        } = entry;
        Ok(match (entry.action, entry.run) {
            (Some(action), None) if action == UNBIND => KeyBinding::Unbind,
            (Some(action), None) => KeyBinding::Action(Binding {
                action,
                args,
                help,
                group,
            }),
            // the help screen shows the command when there's no help text
            (None, Some(command)) => KeyBinding::Run(Binding {
                action: RUN_ACTION.into(),
                help: Some(help.unwrap_or_else(|| command.clone())),
                args: vec![command],
                group,
            }),
            _ => return Err("needs exactly one of 'action' or 'run'"),
        })
    }
}

/// An action name is short for `{ action = "..." }`
impl<'de> Deserialize<'de> for KeyBinding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read;
        impl<'de> Visitor<'de> for Read {
            type Value = KeyBinding;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an action name or a table")
            }
            fn visit_str<E: de::Error>(self, action: &str) -> Result<KeyBinding, E> {
                let entry = Entry {
                    action: Some(action.into()),
                    ..Entry::default()
                };
                entry.try_into().map_err(E::custom)
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<KeyBinding, A::Error> {
                let entry = Entry::deserialize(de::value::MapAccessDeserializer::new(map))?;
                entry.try_into().map_err(de::Error::custom)
            }
        }
        deserializer.deserialize_any(Read)
    }
}

/// Binds entries in order (defaults first, then the user's)
///
/// An unknown action or wrong arguments are reported and the entry skipped,
/// so the key keeps whatever was bound before: its default. `themes` are
/// the theme names `set_theme` can take; `lua_actions` the actions
/// `config.lua` defined, which take any arguments.
pub fn bind<'a>(
    keymap: &mut KeyMap,
    entries: impl IntoIterator<Item = (&'a String, &'a KeyBinding)>,
    themes: &[&str],
    lua_actions: &[&str],
    problems: &mut Problems,
) {
    for (sequence, binding) in entries {
        let path = format!("keys.{sequence}");
        match binding {
            _ if sequence.is_empty() => problems.add(&path, "a key binding can't be empty"),
            KeyBinding::Unbind => keymap.unbind(sequence),
            KeyBinding::Run(binding) => keymap.bind(sequence, binding.clone()),
            KeyBinding::Action(binding) if lua_actions.contains(&binding.action.as_str()) => {
                keymap.bind(sequence, binding.clone());
            }
            KeyBinding::Action(binding) => match find_action(&binding.action) {
                None => {
                    let valid = ACTIONS.iter().map(|a| a.name);
                    let valid = valid.chain(lua_actions.iter().copied()).chain([UNBIND]);
                    let valid: Vec<&str> = valid.collect();
                    problems.add(&path, unknown_message("value", &binding.action, valid));
                }
                Some(action) => match action.check_args(&binding.args, themes) {
                    Ok(()) => keymap.bind(sequence, binding.clone()),
                    Err(message) => problems.add(&path, message),
                },
            },
        }
    }
}
