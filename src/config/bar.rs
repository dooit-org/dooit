//! `[[bar]]`: entries turned into widgets, and the ticker's keys
//!
//! An entry's common settings are read with the rest of the file. Its own
//! settings are read by type (`WidgetKind`) once the file is loaded, over the
//! type's defaults; a type that isn't built in waits for `config.lua`, which
//! may define it with `dooit.widget`, and is reported only if it doesn't.

use std::sync::LazyLock;

use serde::Deserialize;
use toml::{Table, Value};

use super::problems::unknown_message;
use super::values::{Color, Template, VALUE, style};
use super::{Problems, read};
use crate::bar::{BarWidget, External, LuaWidget, Source, WidgetKind, Width, widget_types};
use crate::keys::{Binding, KeyMap, parse_sequence};

/// One `[[bar]]` entry: what every widget takes, and the rest
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BarEntry {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// 0: share the free space
    pub width: Option<u16>,
    pub format: Option<Template<VALUE>>,
    pub color: Option<Color>,
    pub bg: Option<Color>,
    pub bold: Option<bool>,
    /// The type's own settings, as written: a Lua widget's options
    #[serde(flatten)]
    pub options: Table,
    /// A built-in type with its settings read; `None` for a rejected entry
    /// and a type `config.lua` may define
    #[serde(skip)]
    pub widget: Option<WidgetKind>,
}

/// What each type's settings are when an entry leaves them out
const WIDGET_DEFAULTS: &str = r#"
clock = { time_format = "%H:%M:%S" }
date = { date_format = "%b %d" }
workspace = { no_workspace_text = "" }
text = { text = "" }
platform = { icon = true }
ticker = { resume_key = "s", stop_key = "S", default_text = "No Timers", paused_text = "Paused" }
status_icons = { completed_icon = "\uf14a ", pending_icon = "\uf0c8 ", overdue_icon = "\uf2d3 " }
command = { every = 5 }
"#;

static DEFAULTS: LazyLock<Table> =
    LazyLock::new(|| WIDGET_DEFAULTS.parse().expect("widget defaults parse"));

/// Reads each built-in entry's own settings, reporting what's wrong
pub fn check(entries: &mut [BarEntry], problems: &mut Problems) {
    for (index, entry) in entries.iter_mut().enumerate() {
        let at = format!("bar[{}]", index + 1);
        let Some(kind) = entry.kind.clone() else {
            problems.add(&at, "needs a 'type'");
            continue;
        };
        if widget_types().any(|t| t == kind) {
            let defaults = DEFAULTS.get(&kind).cloned();
            let tagged = |settings| Value::Table(Table::from_iter([(kind.clone(), settings)]));
            let base = tagged(defaults.unwrap_or(Value::Table(Table::new())));
            let user = tagged(Value::Table(entry.options.clone()));
            entry.widget = read(&base, user, &at, 1, problems);
        }
    }
}

/// A key a ticker widget binds to one of its actions
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickerKey {
    /// The setting it came from, for problems (`bar[3].resume_key`)
    pub path: String,
    pub sequence: String,
    pub action: &'static str,
}

/// The widgets the entries describe, and the keys their tickers bind;
/// `lua_widgets` are the types `config.lua` defined
///
/// An unknown type is reported and skipped.
pub fn build(
    entries: &[BarEntry],
    lua_widgets: &[LuaWidget],
    problems: &mut Problems,
) -> (Vec<BarWidget>, Vec<TickerKey>) {
    let mut widgets = Vec::new();
    let mut keys = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let at = format!("bar[{}]", index + 1);
        let Some(name) = entry.kind.as_deref() else {
            continue;
        };
        let lua_widget = lua_widgets.iter().find(|w| w.name == name);
        let kind = match (lua_widget, &entry.widget) {
            (Some(widget), _) => WidgetKind::External(External {
                source: Source::Lua {
                    widget: widget.clone(),
                    options: entry.options.clone(),
                },
                text: Default::default(),
            }),
            (None, Some(kind)) => kind.clone(),
            // reported when the file was read
            (None, None) if widget_types().any(|t| t == name) => continue,
            (None, None) => {
                let mut names: Vec<&str> = widget_types().collect();
                names.extend(lua_widgets.iter().map(|w| w.name.as_str()));
                let message = unknown_message("value", name, names);
                problems.add(&format!("{at}.type"), message);
                continue;
            }
        };
        let kind = match kind {
            WidgetKind::Ticker {
                ref resume_key,
                ref stop_key,
                ..
            } => {
                let settings = [
                    ("resume_key", resume_key, "ticker_resume"),
                    ("stop_key", stop_key, "ticker_stop"),
                ];
                for (setting, sequence, action) in settings {
                    if !sequence.is_empty() {
                        let path = format!("{at}.{setting}");
                        let sequence = sequence.clone();
                        keys.push(TickerKey {
                            path,
                            sequence,
                            action,
                        });
                    }
                }
                kind
            }
            WidgetKind::Command { run, every } => WidgetKind::External(External {
                source: Source::Command {
                    run,
                    every: every.get(),
                },
                text: Default::default(),
            }),
            kind => kind,
        };
        let mut widget = BarWidget::new(kind);
        match entry.width {
            Some(0) => widget.width = Width::Fill,
            Some(n) => widget.width = Width::Fixed(n),
            None => {}
        }
        if let Some(format) = &entry.format {
            widget.format = format.0.clone();
        }
        widget.style = style(&entry.color, &entry.bg, entry.bold);
        widgets.push(widget);
    }
    (widgets, keys)
}

/// Binds the tickers' keys, after `[keys]`
///
/// A ticker key never replaces another binding: a key that's taken, or that
/// starts or is the start of a longer one (`g` and `gg`), is reported and
/// left as it is.
pub fn bind_ticker_keys(keymap: &mut KeyMap, keys: &[TickerKey], problems: &mut Problems) {
    for key in keys {
        let wanted = parse_sequence(&key.sequence);
        let clash = keymap.bindings().find_map(|(written, binding)| {
            let bound = parse_sequence(written);
            let overlaps = bound.starts_with(&wanted) || wanted.starts_with(&bound);
            overlaps.then(|| (written.to_string(), binding.action.clone(), bound == wanted))
        });
        match clash {
            // another ticker bound it already
            Some((_, action, true)) if action == key.action => {}
            Some((written, action, _)) => problems.add(
                &key.path,
                format!(
                    "'{}' clashes with the key '{written}' ({action}), so the ticker \
                     doesn't use it; pick another key, or unbind '{written}' in [keys]",
                    key.sequence
                ),
            ),
            None => keymap.bind(&key.sequence, Binding::action(key.action)),
        }
    }
}
