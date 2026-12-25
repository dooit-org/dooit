//! `config.toml`: reading it over the built-in defaults
//!
//! Order: the defaults (`default.toml`, built in), then the user's
//! `config.toml` (or `-c some.toml`), then `config.lua` (`crate::lua`), which
//! wins. Tables merge setting by setting; lists are replaced whole. Key
//! bindings are read apart, after the defaults, so a user binding that's
//! rejected leaves the default one in place.
//!
//! serde reads the merged table into `Config`. A mistake never stops dooit:
//! the setting that won't read is reported in `Problems` and dropped, so its
//! default applies, and the rest is read again (`read`).

pub mod apply;
pub mod bar;
mod closest;
pub mod keys;
pub mod problems;
pub mod themes;
pub mod values;

pub use apply::{apply, apply_with_lua};
pub use closest::closest;
pub use keys::KeyBinding;
pub use problems::Problems;

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_path_to_error::Segment;
use toml::{Table, Value};

use crate::app::Settings;
use crate::appearance::Appearance;
use crate::dashboard::Dashboard;
use crate::format::{Formats, TodoColumn, TodoFormats, WorkspaceFormats};
use bar::BarEntry;

/// The built-in defaults; a user's file only needs what differs
pub const DEFAULT_TOML: &str = include_str!("default.toml");

/// What `dooit config init` writes: every setting, commented out
pub const TEMPLATE_TOML: &str = include_str!("template.toml");

/// The settings in effect: the user's over the defaults
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The theme's name, known to exist
    pub theme: String,
    /// The user's themes, in file order: each colour (or `extends`) by name
    #[serde(default)]
    pub themes: IndexMap<String, IndexMap<String, String>>,
    pub general: Settings,
    pub layout: Layout,
    /// The default bindings
    pub keys: IndexMap<String, KeyBinding>,
    /// The user's bindings, bound after the defaults: one replaces a default
    /// in place
    #[serde(skip)]
    pub user_keys: IndexMap<String, KeyBinding>,
    pub todo: TodoFormats,
    pub workspace: WorkspaceFormats,
    pub dashboard: Dashboard,
    pub appearance: Appearance,
    pub bar: Vec<BarEntry>,
}

/// `[layout]`
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub workspaces: Vec<WorkspaceColumn>,
    pub todos: Vec<TodoColumn>,
    /// What an empty cell shows, dim
    pub empty: String,
}

/// A column of the workspace pane; only the description so far
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceColumn {
    Description,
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

/// `default.toml`, parsed and read
static DEFAULTS: LazyLock<(Value, Config)> = LazyLock::new(|| {
    let table: Table = DEFAULT_TOML.parse().expect("default.toml parses");
    let base = Value::Table(table);
    let config = read_config(&base, Table::new(), &mut Problems::default());
    (base, config)
});

/// The defaults alone
pub fn defaults() -> &'static Config {
    &DEFAULTS.1
}

/// The defaults with whatever is valid in the file at `path` on top
///
/// A missing file isn't a problem: dooit runs on its defaults.
pub fn load(path: &Path) -> (Config, Problems) {
    if !path.exists() {
        return (defaults().clone(), Problems::new(Some(path), ""));
    }
    match std::fs::read_to_string(path) {
        Ok(text) => load_str(&text, Some(path)),
        Err(error) => {
            let mut problems = Problems::new(Some(path), "");
            problems.add_general(format!("could not read the file, using defaults: {error}"));
            (defaults().clone(), problems)
        }
    }
}

/// `load` for text already read; `path` only names the file in messages
pub fn load_str(text: &str, path: Option<&Path>) -> (Config, Problems) {
    let mut problems = Problems::new(path, text);
    match text.parse::<Table>() {
        Ok(user) => {
            let config = read_config(&DEFAULTS.0, user, &mut problems);
            (config, problems)
        }
        Err(error) => {
            let mut message = error.message().trim().replace('\n', ", ");
            if let Some(span) = error.span() {
                let line = text[..span.start.min(text.len())].matches('\n').count() + 1;
                message = format!("{message} (line {line})");
            }
            problems.add_general(format!(
                "could not read the file, using defaults: {message}"
            ));
            (defaults().clone(), problems)
        }
    }
}

/// The user's table over `base`, read, with what serde can't check checked
fn read_config(base: &Value, mut user: Table, problems: &mut Problems) -> Config {
    let user_keys = user.remove("keys");
    let mut config: Config =
        read(base, Value::Table(user), "", 0, problems).expect("default.toml reads");
    if let Some(keys) = user_keys {
        let empty = Value::Table(Table::new());
        config.user_keys = read(&empty, keys, "keys", 0, problems).unwrap_or_default();
    }
    bar::check(&mut config.bar, problems);
    themes::check(&mut config, problems);
    config.dashboard.check(problems);
    config
}

/// Reads `user` merged over `base`; a setting that won't read is reported
/// and dropped from `user`, and the rest read again. `None` if even `base`
/// alone won't read.
///
/// Problems name settings `at` a path, leaving out the first `skip` parts
/// of serde's. A problem inside a setting already dropped is part of that
/// one, so isn't reported again (a list that's now too short).
pub fn read<T: DeserializeOwned>(
    base: &Value,
    mut user: Value,
    at: &str,
    skip: usize,
    problems: &mut Problems,
) -> Option<T> {
    let mut dropped: Vec<String> = Vec::new();
    loop {
        let mut merged = base.clone();
        merge(&mut merged, user.clone());
        let error = match serde_path_to_error::deserialize(merged) {
            Ok(value) => return Some(value),
            Err(error) => error,
        };
        let segments: Vec<&Segment> = error.path().iter().collect();
        let path = name(at, &segments[skip.min(segments.len())..]);
        let within = |d: &String| {
            d.strip_prefix(&path)
                .is_some_and(|r| r.is_empty() || r.starts_with(['.', '[']))
        };
        if !dropped.iter().any(within) {
            problems.add(&path, error.inner().message());
        }
        dropped.push(path);
        if dropped.len() > 100 || !remove(&mut user, &segments) {
            return T::deserialize(base.clone()).ok();
        }
    }
}

/// Tables merge setting by setting; everything else, lists included, is
/// replaced
pub fn merge(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Table(base), Value::Table(over)) => {
            for (key, value) in over {
                match base.get_mut(&key) {
                    Some(old) => merge(old, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, over) => *base = over,
    }
}

/// A setting's name as problems give it: `bar[2].glyph`
fn name(at: &str, path: &[&Segment]) -> String {
    let mut name = at.to_string();
    for segment in path {
        match segment {
            Segment::Map { key } | Segment::Enum { variant: key } => {
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(key);
            }
            Segment::Seq { index } => name.push_str(&format!("[{}]", index + 1)),
            Segment::Unknown => {}
        }
    }
    name
}

/// Removes the setting at `path` from `user`; a list item (or a part serde
/// can't name) takes its whole list with it. False if there's nothing to
/// remove.
fn remove(user: &mut Value, path: &[&Segment]) -> bool {
    let key = |segment: &Segment| match segment {
        Segment::Map { key } | Segment::Enum { variant: key } => Some(key.clone()),
        _ => None,
    };
    let Some(last) = path.iter().rposition(|s| key(s).is_some()) else {
        return false;
    };
    let (first, rest) = (path[0], &path[1..=last]);
    match (user, key(first)) {
        (Value::Table(table), Some(name)) if rest.is_empty() => table.remove(&name).is_some(),
        (Value::Table(table), Some(name)) => table.get_mut(&name).is_some_and(|v| remove(v, rest)),
        (Value::Array(items), None) => match first {
            Segment::Seq { index } => items.get_mut(*index).is_some_and(|v| remove(v, rest)),
            _ => false,
        },
        _ => false,
    }
}

impl Config {
    /// `[layout] todos`, without repeats; the default if it's empty
    pub fn todo_layout(&self) -> Vec<TodoColumn> {
        let mut columns = Vec::new();
        for column in &self.layout.todos {
            if !columns.contains(column) {
                columns.push(*column);
            }
        }
        match columns.is_empty() {
            true => defaults().layout.todos.clone(),
            false => columns,
        }
    }

    /// `[todo.*]` and `[workspace.description]`: how each column looks
    pub fn formats(&self) -> Formats {
        Formats {
            todo: self.todo.clone(),
            workspace: self.workspace.clone(),
            empty: self.layout.empty.clone(),
        }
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
