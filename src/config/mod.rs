//! `config.toml`: reading it over the built-in defaults
//!
//! Order: the defaults (`default.toml`, built in), then the user's
//! `config.toml` (or `-c some.toml`), then `config.lua` (`crate::lua`), which
//! wins. Tables merge setting by setting; lists and key bindings are replaced
//! whole. A mistake never stops dooit: the bad setting keeps its default and
//! `Problems` says what's wrong, shown at startup.
//!
//! Every section of the schema is checked now; `apply` puts in the ones dooit
//! uses so far (`theme`/`[themes]`, `[general]`, `[layout]`, `[keys]`, `[todo.*]`,
//! `[workspace.description]`, `[dashboard]`, `[appearance]` and `[[bar]]`).
//! Later tickets read their
//! sections from `Config::table` (or add a typed getter here) and apply them.

pub mod apply;
pub mod bar;
mod closest;
pub mod keys;
pub mod problems;
pub mod schema;
pub mod themes;

pub use apply::{apply, apply_with_lua};
pub use closest::closest;
pub use keys::{KeyBinding, KeyEntry};
pub use problems::Problems;

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use toml::de::DeTable;
use toml::{Table, Value};

use crate::app::Settings;
use crate::appearance::{Appearance, BorderKind};
use crate::dashboard::{Align, Dashboard};
use crate::format::{Formats, TodoColumn};
use crate::theme::{BUILTIN_THEMES, Theme};
use schema::{merge, validate};

/// The built-in defaults; a user's file only needs what differs
pub const DEFAULT_TOML: &str = include_str!("default.toml");

/// What `dooit config init` writes: every setting, commented out
pub const TEMPLATE_TOML: &str = include_str!("template.toml");

/// The settings in effect: the user's over the defaults, all checked
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Every setting, by section, in the shape the schema guarantees. `keys`
    /// has each user binding replacing the default one whole.
    pub table: Table,
    /// The default bindings, then the user's in file order: binding them in
    /// this order lets a user entry replace a default in place
    pub keys: Vec<KeyEntry>,
}

/// Which files hold the user's config
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigFiles {
    pub toml: PathBuf,
    pub lua: PathBuf,
}

/// The config files in `dir`, with `-c <path>` replacing the one of its kind:
/// a `.toml` path replaces `config.toml`, anything else `config.lua`
pub fn files(dir: &Path, cli: Option<&Path>) -> ConfigFiles {
    let mut files = ConfigFiles {
        toml: dir.join("config.toml"),
        lua: dir.join("config.lua"),
    };
    if let Some(path) = cli {
        if path.extension().is_some_and(|e| e == "toml") {
            files.toml = path.to_path_buf();
        } else {
            files.lua = path.to_path_buf();
        }
    }
    files
}

/// The defaults alone
pub fn defaults() -> Config {
    let mut problems = Problems::new(None, DEFAULT_TOML);
    let table = parse(DEFAULT_TOML, &mut problems).expect("default.toml parses");
    assert!(problems.is_empty(), "{:?}", problems.messages);
    let keys = keys::entries(section(&table, "keys"));
    Config { table, keys }
}

/// The defaults with whatever is valid in the file at `path` on top
///
/// A missing file isn't a problem: dooit runs on its defaults.
pub fn load(path: &Path) -> (Config, Problems) {
    if !path.exists() {
        return (defaults(), Problems::new(Some(path), ""));
    }
    match std::fs::read_to_string(path) {
        Ok(text) => load_str(&text, Some(path)),
        Err(error) => {
            let mut problems = Problems::new(Some(path), "");
            problems.add_general(format!("could not read the file, using defaults: {error}"));
            (defaults(), problems)
        }
    }
}

/// `load` for text already read; `path` only names the file in messages
pub fn load_str(text: &str, path: Option<&Path>) -> (Config, Problems) {
    let mut problems = Problems::new(path, text);
    let defaults = defaults();
    let Some(mut user) = parse(text, &mut problems) else {
        return (defaults, problems);
    };

    // a key binding is replaced as a whole, not merged field by field
    let user_keys = match user.remove("keys") {
        Some(Value::Table(keys)) => keys,
        _ => Table::new(),
    };
    let mut table = defaults.table;
    merge(&mut table, user);
    let mut keys = defaults.keys;
    keys.extend(keys::entries(&user_keys));
    if let Some(Value::Table(merged)) = table.get_mut("keys") {
        merged.extend(user_keys);
    }

    themes::check(&mut table, &mut problems);
    (Config { table, keys }, problems)
}

/// Parses and checks a file's text; `None` if it isn't valid TOML
fn parse(text: &str, problems: &mut Problems) -> Option<Table> {
    match DeTable::parse(text) {
        Ok(document) => Some(validate(&document, problems)),
        Err(error) => {
            let mut message = error.message().trim().replace('\n', ", ");
            if let Some(span) = error.span() {
                let line = problems.line_of(&span).unwrap_or(1);
                let column = text[..span.start.min(text.len())]
                    .rsplit('\n')
                    .next()
                    .map_or(0, |l| l.chars().count())
                    + 1;
                message = format!("{message} (line {line}, column {column})");
            }
            problems.add_general(format!(
                "could not read the file, using defaults: {message}"
            ));
            None
        }
    }
}

/// A section of a checked config (empty if it isn't there)
fn section<'a>(table: &'a Table, name: &str) -> &'a Table {
    static EMPTY: std::sync::LazyLock<Table> = std::sync::LazyLock::new(Table::new);
    table.get(name).and_then(Value::as_table).unwrap_or(&EMPTY)
}

impl Config {
    /// A setting by its path (`["todo", "due", "date_format"]`)
    pub fn get(&self, path: &[&str]) -> Option<&Value> {
        let (first, rest) = path.split_first()?;
        rest.iter()
            .try_fold(self.table.get(*first)?, |value, key| value.get(*key))
    }

    fn bool(&self, path: &[&str]) -> bool {
        self.get(path).and_then(Value::as_bool).unwrap_or_default()
    }

    fn strings(&self, path: &[&str]) -> Vec<String> {
        self.get(path)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|i| i.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The theme's name (`theme`), known to exist
    pub fn theme(&self) -> &str {
        self.get(&["theme"])
            .and_then(Value::as_str)
            .unwrap_or(BUILTIN_THEMES[0])
    }

    /// Every theme: the built-ins, then the user's `[themes]` in file order
    pub fn themes(&self) -> Vec<Theme> {
        themes::build(section(&self.table, "themes"))
    }

    /// `[general]`
    pub fn settings(&self) -> Settings {
        Settings {
            confirm_delete: self.bool(&["general", "confirm_delete"]),
            expand_workspaces: self.bool(&["general", "expand_workspaces"]),
            expand_todos: self.bool(&["general", "expand_todos"]),
        }
    }

    /// `[layout] todos`
    pub fn todo_layout(&self) -> Vec<TodoColumn> {
        self.strings(&["layout", "todos"])
            .iter()
            .filter_map(|name| TodoColumn::from_name(name))
            .collect()
    }

    /// `[todo.*]` and `[workspace.description]`: how each column looks
    pub fn formats(&self) -> Formats {
        let table = |name| self.table.get(name).and_then(Value::as_table);
        Formats::from_config(table("todo"), table("workspace"))
    }

    fn text(&self, path: &[&str]) -> Option<&str> {
        self.get(path).and_then(Value::as_str)
    }

    /// `[dashboard]`
    pub fn dashboard(&self) -> Dashboard {
        let defaults = Dashboard::default();
        Dashboard {
            lines: self.strings(&["dashboard", "lines"]),
            align: self
                .text(&["dashboard", "align"])
                .and_then(Align::from_name)
                .unwrap_or(defaults.align),
            date_format: self
                .text(&["dashboard", "date_format"])
                .map_or(defaults.date_format, String::from),
        }
    }

    /// `[appearance]`
    pub fn appearance(&self) -> Appearance {
        let defaults = Appearance::default();
        let border = |key| {
            self.text(&["appearance", key])
                .and_then(BorderKind::from_name)
        };
        Appearance {
            unfocused_opacity: self
                .get(&["appearance", "unfocused_opacity"])
                .and_then(Value::as_integer)
                .and_then(|n| u8::try_from(n).ok())
                .unwrap_or(defaults.unfocused_opacity),
            border: border("border").unwrap_or(defaults.border),
            focused_border: border("focused_border").unwrap_or(defaults.focused_border),
        }
    }

    /// `[layout] workspaces`; only `description` exists so far
    pub fn workspace_layout(&self) -> Vec<String> {
        self.strings(&["layout", "workspaces"])
    }
}

/// `dooit config init`: writes the starter file into `dir`, never over an
/// existing one
pub fn init(dir: &Path) -> Result<PathBuf, String> {
    let target = dir.join("config.toml");
    if target.exists() {
        return Err(format!(
            "{} already exists, not overwriting it.",
            target.display()
        ));
    }
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)?;
        file.write_all(TEMPLATE_TOML.as_bytes())
    };
    write().map_err(|e| format!("Couldn't write {}: {e}", target.display()))?;
    Ok(target)
}

#[cfg(test)]
mod tests;
