//! `[[bar]]`: checked entries turned into widgets, and the ticker's keys
//!
//! The schema has already checked every setting, so building can't fail on a
//! value; what's left for here is what the schema can't know: whether a type
//! exists (`config.lua` may define more, ticket 14) and whether the ticker's
//! keys are free.

use toml::{Table, Value};

use super::{Config, Problems};
use crate::app::Mode;
use crate::bar::{
    BarWidget, DEFAULT_DATE_FORMAT, DEFAULT_TIME_FORMAT, External, ModeLook, POWERLINE_GLYPHS,
    PlatformInfo, Source, WIDGET_TYPES, WidgetKind, Width,
};
use crate::keys::{Binding, KeyMap, parse_sequence};
use crate::markup::{Markup, TextStyle};

/// dooit-extras' ticker keys
pub const DEFAULT_RESUME_KEY: &str = "s";
pub const DEFAULT_STOP_KEY: &str = "S";

/// One checked `[[bar]]` entry, with its place in the file
pub struct BarEntry<'a> {
    /// 1-based, as problems name it (`bar[3]`)
    pub number: usize,
    pub table: &'a Table,
}

impl BarEntry<'_> {
    fn path(&self, setting: &str) -> Vec<String> {
        vec![format!("bar[{}]", self.number), setting.to_string()]
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.table.get(name).and_then(Value::as_str)
    }

    fn markup(&self, name: &str, default: &str) -> Markup {
        Markup::parse(self.text(name).unwrap_or(default))
    }
}

/// A key a ticker widget binds to one of its actions
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickerKey {
    /// The setting it came from, for problems (`bar[3].resume_key`)
    pub path: Vec<String>,
    pub sequence: String,
    pub action: &'static str,
}

impl Config {
    /// The checked `[[bar]]` entries; entries the schema rejected are left
    /// out (their numbers with them)
    pub fn bar_entries(&self) -> Vec<BarEntry<'_>> {
        let items = self.get(&["bar"]).and_then(Value::as_array);
        items
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(index, item)| {
                let table = item.as_table().filter(|t| t.contains_key("type"))?;
                Some(BarEntry {
                    number: index + 1,
                    table,
                })
            })
            .collect()
    }
}

/// The widgets the entries describe, and the keys their tickers bind
///
/// An unknown type is reported and skipped.
pub fn build(entries: &[BarEntry], problems: &mut Problems) -> (Vec<BarWidget>, Vec<TickerKey>) {
    let mut widgets = Vec::new();
    let mut keys = Vec::new();
    for entry in entries {
        let kind_name = entry.text("type").unwrap_or_default();
        let Some(kind) = kind(entry, kind_name, &mut keys) else {
            problems.unknown(&entry.path("type"), kind_name, WIDGET_TYPES.iter().copied());
            continue;
        };
        let mut widget = BarWidget::new(kind);
        let width = entry.table.get("width").and_then(Value::as_integer);
        widget.width = match width {
            Some(0) => Width::Fill,
            Some(n) => Width::Fixed(n.clamp(1, u16::MAX.into()) as u16),
            None => widget.width,
        };
        if let Some(format) = entry.text("format") {
            widget.format = Markup::parse(format);
        }
        widget.style = style(entry.table);
        widgets.push(widget);
    }
    (widgets, keys)
}

/// `color`, `bg` and `bold` of a table
fn style(table: &Table) -> TextStyle {
    let text = |name| table.get(name).and_then(Value::as_str);
    TextStyle::from_settings(
        text("color"),
        text("bg"),
        table.get("bold").and_then(Value::as_bool),
    )
}

/// The widget kind an entry describes; `None` if the type isn't built in
fn kind(entry: &BarEntry, name: &str, keys: &mut Vec<TickerKey>) -> Option<WidgetKind> {
    Some(match name {
        "mode" => WidgetKind::Mode(mode_looks(entry)),
        "spacer" => WidgetKind::Spacer,
        "clock" => WidgetKind::Clock {
            time_format: entry
                .text("time_format")
                .unwrap_or(DEFAULT_TIME_FORMAT)
                .into(),
        },
        "date" => WidgetKind::Date {
            date_format: entry
                .text("date_format")
                .unwrap_or(DEFAULT_DATE_FORMAT)
                .into(),
        },
        "user" => WidgetKind::User,
        "workspace" => WidgetKind::Workspace {
            no_workspace_text: entry.markup("no_workspace_text", ""),
        },
        "text" => WidgetKind::Text(entry.markup("text", "")),
        "platform" => WidgetKind::Platform {
            info: PlatformInfo::detect(),
            icon: entry
                .table
                .get("icon")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        },
        "ticker" => {
            let settings = [
                ("resume_key", DEFAULT_RESUME_KEY, "ticker_resume"),
                ("stop_key", DEFAULT_STOP_KEY, "ticker_stop"),
            ];
            for (setting, default, action) in settings {
                let sequence = entry.text(setting).unwrap_or(default);
                if !sequence.is_empty() {
                    keys.push(TickerKey {
                        path: entry.path(setting),
                        sequence: sequence.into(),
                        action,
                    });
                }
            }
            WidgetKind::Ticker {
                default_text: entry.markup("default_text", "No Timers"),
                paused_text: entry.markup("paused_text", "Paused"),
            }
        }
        "status_icons" => WidgetKind::StatusIcons {
            completed: entry.markup("completed_icon", "\u{f14a} "),
            pending: entry.markup("pending_icon", "\u{f0c8} "),
            overdue: entry.markup("overdue_icon", "\u{f2d3} "),
        },
        "workspace_progress" => WidgetKind::WorkspaceProgress,
        "powerline" => {
            let glyph = entry.text("glyph").unwrap_or_default();
            let (_, glyph) = POWERLINE_GLYPHS.iter().find(|(n, _)| *n == glyph)?;
            WidgetKind::Powerline(glyph)
        }
        "command" => WidgetKind::External(External {
            source: Source::Command {
                run: entry.text("run").unwrap_or_default().into(),
                every: entry
                    .table
                    .get("every")
                    .and_then(Value::as_integer)
                    .map_or(5, |n| n.max(1) as u64),
            },
            text: Markup::default(),
        }),
        _ => return None,
    })
}

/// `modes = { insert = { label = "INS", bg = "green" } }`
fn mode_looks(entry: &BarEntry) -> Vec<(Mode, ModeLook)> {
    let Some(modes) = entry.table.get("modes").and_then(Value::as_table) else {
        return Vec::new();
    };
    const MODES: [Mode; 5] = [
        Mode::Normal,
        Mode::Insert,
        Mode::Search,
        Mode::Sort,
        Mode::Confirm,
    ];
    MODES
        .into_iter()
        .filter_map(|mode| {
            let look = modes.get(&mode.name().to_lowercase())?.as_table()?;
            let label = look.get("label").and_then(Value::as_str).map(Markup::parse);
            Some((
                mode,
                ModeLook {
                    label,
                    style: style(look),
                },
            ))
        })
        .collect()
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
            Some((written, action, _)) => problems.add_at(
                &key.path,
                // a default key has no line of its own: its entry's
                problems.line(&key.path).or(problems.line(&key.path[..1])),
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
