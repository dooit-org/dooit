//! What `config.toml` may contain, and checking a parsed file against it
//!
//! A port of the Python TOML schema. Checking never fails: every bad entry is
//! reported in `Problems` and left out, so its default applies, and the rest
//! of its table is still checked. What comes out is plain `toml` values that
//! are known to be the right shape, so code reading them can't go wrong.
//!
//! The schema is data (`Check`), one entry per setting: a later ticket adds
//! or tightens a setting by editing its entry in `SCHEMA`.

use toml::de::{DeTable, DeValue};
use toml::{Spanned, Table, Value};

use super::keys;
use super::problems::Problems;
use crate::appearance::BorderKind;
use crate::dashboard::{Align, PLACEHOLDERS};
use crate::theme::COLOR_NAMES;

/// How to check one setting
pub enum Check {
    Text,
    Bool,
    /// A whole number above 0
    Positive,
    /// A whole number from 1 to 100
    Opacity,
    /// A theme colour name, `#RRGGBB` or `#RGB`
    Color,
    /// A strftime pattern (`%Y-%m-%d`)
    DateFormat,
    /// One of these words
    Choice(&'static [&'static str]),
    /// A table with exactly these settings, each checked on its own
    Table(&'static [(&'static str, Check)]),
    /// A list of column names, each one of these, without repeats; an empty
    /// list keeps the default
    Columns(&'static [&'static str]),
    /// A list whose items all pass the check, of this length if given
    List(&'static Check, Option<usize>),
    /// A description template: `{description}`, plus counts when
    /// `with_children`; colour markup allowed
    DescriptionFormat {
        counts: &'static [&'static str],
        with_children: bool,
    },
    /// A template with these placeholders (`""` is `{}`); colour markup
    /// allowed
    Format(&'static [&'static str]),
    /// Text with colour markup
    Markup,
    /// Anything with its own rules (`[keys]`, `[themes]`, `[[bar]]`)
    Custom(CustomCheck),
}

/// Checks a value at a path, returning the cleaned value or `None` to drop it
pub type CustomCheck = fn(&Spanned<DeValue>, &[String], &mut Problems) -> Option<Value>;

pub const TODO_COLUMNS: &[&str] = &[
    "status",
    "description",
    "due",
    "urgency",
    "effort",
    "recurrence",
];
pub const WORKSPACE_COLUMNS: &[&str] = &["description"];
/// Counts are only allowed in `format_with_children`, so they never show as zeros
const TODO_COUNTS: &[&str] = &["done", "total", "remaining", "percent"];
const WORKSPACE_COUNTS: &[&str] = &["done", "total", "remaining", "percent", "workspaces"];

const STYLED_TEXT: Check = Check::Table(&[
    ("text", Check::Text),
    ("color", Check::Color),
    ("bg", Check::Color),
    ("bold", Check::Bool),
]);

/// Which sub-items make a workspace use `format_with_children`
pub const WORKSPACE_CHILDREN: &[&str] = &["any", "todos", "workspaces"];

/// `[todo.description]` and `[workspace.description]`, which differ in the
/// counts `format_with_children` can use (and `children`, for workspaces)
macro_rules! description {
    ($counts:expr $(, $extra:expr)*) => {
        Check::Table(&[
            (
                "format",
                Check::DescriptionFormat {
                    counts: $counts,
                    with_children: false,
                },
            ),
            (
                "format_with_children",
                Check::DescriptionFormat {
                    counts: $counts,
                    with_children: true,
                },
            ),
            ("highlight_tags", Check::Color),
            ("tag_format", Check::Format(&[""])),
            ("highlight_links", Check::Color),
            ("strike_completed", Check::Bool),
            ("dim_completed", Check::Bool),
            $($extra,)*
        ])
    };
}

/// The whole file
pub const SCHEMA: Check = Check::Table(&[
    ("theme", Check::Text),
    ("themes", Check::Custom(themes)),
    (
        "general",
        Check::Table(&[
            ("confirm_delete", Check::Bool),
            ("expand_workspaces", Check::Bool),
            ("expand_todos", Check::Bool),
        ]),
    ),
    (
        "layout",
        Check::Table(&[
            ("workspaces", Check::Columns(WORKSPACE_COLUMNS)),
            ("todos", Check::Columns(TODO_COLUMNS)),
        ]),
    ),
    ("keys", Check::Custom(keys::check)),
    (
        "todo",
        Check::Table(&[
            (
                "status",
                Check::Table(&[
                    ("pending", STYLED_TEXT),
                    ("completed", STYLED_TEXT),
                    ("overdue", STYLED_TEXT),
                ]),
            ),
            (
                "due",
                Check::Table(&[
                    ("date_format", Check::DateFormat),
                    ("time_format", Check::DateFormat),
                    ("casual", Check::Bool),
                    ("today", STYLED_TEXT),
                    (
                        "icons",
                        Check::Table(&[
                            ("pending", STYLED_TEXT),
                            ("completed", STYLED_TEXT),
                            ("overdue", STYLED_TEXT),
                        ]),
                    ),
                    ("color", Check::Color),
                    ("bg", Check::Color),
                    ("bold", Check::Bool),
                ]),
            ),
            (
                "urgency",
                Check::Table(&[
                    ("icons", Check::List(&Check::Text, Some(4))),
                    ("colors", Check::List(&Check::Color, Some(4))),
                    ("bold", Check::Bool),
                    ("bg", Check::Color),
                ]),
            ),
            (
                "effort",
                Check::Table(&[
                    ("icon", Check::Text),
                    ("show_zero", Check::Bool),
                    ("style_icon_only", Check::Bool),
                    ("color", Check::Color),
                    ("bg", Check::Color),
                    ("bold", Check::Bool),
                ]),
            ),
            (
                "recurrence",
                Check::Table(&[
                    ("icon", Check::Text),
                    ("style_icon_only", Check::Bool),
                    ("color", Check::Color),
                    ("bg", Check::Color),
                    ("bold", Check::Bool),
                ]),
            ),
            ("description", description!(TODO_COUNTS)),
        ]),
    ),
    (
        "workspace",
        Check::Table(&[(
            "description",
            description!(
                WORKSPACE_COUNTS,
                ("children", Check::Choice(WORKSPACE_CHILDREN))
            ),
        )]),
    ),
    (
        "dashboard",
        Check::Table(&[
            ("align", Check::Choice(&Align::NAMES)),
            ("lines", Check::Custom(dashboard_lines)),
            ("date_format", Check::DateFormat),
        ]),
    ),
    (
        "appearance",
        Check::Table(&[
            ("unfocused_opacity", Check::Opacity),
            ("border", Check::Choice(&BorderKind::NAMES)),
            ("focused_border", Check::Choice(&BorderKind::NAMES)),
        ]),
    ),
    ("bar", Check::Custom(bar)),
]);

/// One setting in `SCHEMA`, for the checks that the starter file and the
/// docs leave none out
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// Where it is: `["todo", "due", "casual"]`. Settings with their own
    /// rules (`themes`, `keys`, `bar`, `dashboard.lines`) are one entry each.
    pub path: Vec<&'static str>,
    /// Part of a styled entry like `pending = { text = "o", color = "red" }`,
    /// whose parts (`text`, `label`, `color`, `bg`, `bold`) are explained
    /// once rather than shown for every entry
    pub in_entry: bool,
}

/// Every setting in `SCHEMA`, in schema order
pub fn settings() -> Vec<Setting> {
    fn walk(fields: &[(&'static str, Check)], path: &[&'static str], out: &mut Vec<Setting>) {
        let in_entry = fields.iter().all(|(name, _)| ENTRY_PARTS.contains(name));
        for (name, check) in fields {
            let mut child = path.to_vec();
            child.push(name);
            match check {
                Check::Table(inner) => walk(inner, &child, out),
                _ => out.push(Setting {
                    path: child,
                    in_entry,
                }),
            }
        }
    }
    let Check::Table(fields) = &SCHEMA else {
        unreachable!()
    };
    let mut out = Vec::new();
    walk(fields, &[], &mut out);
    out
}

/// What a styled entry is made of
const ENTRY_PARTS: &[&str] = &["text", "label", "color", "bg", "bold"];

/// Checks a parsed file against `SCHEMA`
pub fn validate(document: &Spanned<DeTable>, problems: &mut Problems) -> Table {
    let Check::Table(fields) = &SCHEMA else {
        unreachable!()
    };
    check_table(document.get_ref(), fields, &[], problems)
}

/// Tables merge setting by setting; everything else, lists included, is
/// replaced
pub fn merge(base: &mut Table, over: Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (Some(Value::Table(old)), Value::Table(new)) => merge(old, new),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

impl Check {
    /// The cleaned value, or `None` (with a problem recorded) to drop it
    pub fn check(
        &self,
        value: &Spanned<DeValue>,
        path: &[String],
        problems: &mut Problems,
    ) -> Option<Value> {
        let inner = value.get_ref();
        match self {
            Check::Text => text(value, path, problems).map(Value::String),
            Check::DateFormat => {
                let pattern = text(value, path, problems)?;
                if !is_strftime(&pattern) {
                    let message =
                        format!("expected a strftime pattern like '%Y-%m-%d', got '{pattern}'");
                    problems.add(path, message);
                    return None;
                }
                Some(Value::String(pattern))
            }
            Check::Bool => match inner {
                DeValue::Boolean(b) => Some(Value::Boolean(*b)),
                _ => mistyped(value, "true or false", path, problems),
            },
            Check::Positive => {
                let n = integer(value, path, problems)?;
                if n < 1 {
                    problems.add(path, "expected a number above 0");
                    return None;
                }
                Some(Value::Integer(n))
            }
            Check::Opacity => {
                let n = integer(value, path, problems)?;
                if !(1..=100).contains(&n) {
                    problems.add(path, "expected a number from 1 to 100");
                    return None;
                }
                Some(Value::Integer(n))
            }
            Check::Color => color_value(value, path, problems).map(Value::String),
            Check::Choice(choices) => {
                let word = text(value, path, problems)?;
                if !choices.contains(&word.as_str()) {
                    problems.unknown(path, &word, choices.iter().copied());
                    return None;
                }
                Some(Value::String(word))
            }
            Check::Table(fields) => match inner {
                DeValue::Table(table) => {
                    Some(Value::Table(check_table(table, fields, path, problems)))
                }
                _ => mistyped(value, "a table", path, problems),
            },
            Check::Columns(valid) => columns(value, valid, path, problems),
            Check::List(item, length) => {
                let DeValue::Array(items) = inner else {
                    return mistyped(value, "a list", path, problems);
                };
                if let Some(length) = length
                    && items.len() != *length
                {
                    let message = format!("expected {length} values, got {}", items.len());
                    problems.add(path, message);
                    return None;
                }
                let checked: Vec<Option<Value>> = items
                    .iter()
                    .map(|i| item.check(i, path, problems))
                    .collect();
                checked
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                    .map(Value::Array)
            }
            Check::DescriptionFormat {
                counts,
                with_children,
            } => {
                let format = text(value, path, problems)?;
                let good = description_format(&format, counts, *with_children, path, problems)
                    && markup_ok(&format, path, problems);
                good.then_some(Value::String(format))
            }
            Check::Format(names) => {
                let format = text(value, path, problems)?;
                let good = template_names(&format, names, path, problems)
                    && markup_ok(&format, path, problems);
                good.then_some(Value::String(format))
            }
            Check::Markup => {
                let markup = text(value, path, problems)?;
                markup_ok(&markup, path, problems).then_some(Value::String(markup))
            }
            Check::Custom(check) => check(value, path, problems),
        }
    }
}

/// Checks each setting of a table on its own, so one bad entry never drops
/// the rest
pub fn check_table(
    table: &DeTable,
    fields: &[(&str, Check)],
    path: &[String],
    problems: &mut Problems,
) -> Table {
    let mut result = Table::new();
    for (key, value) in table {
        let name = key.get_ref().as_ref();
        let child = with(path, name);
        problems.record(&child, &key.span());
        match fields.iter().find(|(field, _)| *field == name) {
            Some((_, check)) => {
                if let Some(value) = check.check(value, &child, problems) {
                    result.insert(name.to_string(), value);
                }
            }
            None => match moved(&child) {
                Some(message) => problems.add(&child, message),
                None => problems.unknown_setting(&child, name, fields.iter().map(|(f, _)| *f)),
            },
        }
    }
    result
}

/// Settings of the Python version that dooit v4 renamed or dropped, with
/// what to say instead of "unknown setting"
const MOVED: &[(&[&str], &str)] = &[
    (
        &["todo", "due", "format"],
        "renamed to 'date_format' (`format` is always a template now)",
    ),
    (&["appearance", "css"], "dooit v4 has no CSS, remove it"),
];

fn moved(path: &[String]) -> Option<&'static str> {
    MOVED
        .iter()
        .find(|(old, _)| old.iter().eq(path.iter()))
        .map(|(_, message)| *message)
}

/// `path` with one more key
pub fn with(path: &[String], key: &str) -> Vec<String> {
    let mut child = path.to_vec();
    child.push(key.to_string());
    child
}

/// The text, or `None` with "expected text" recorded
pub fn text(value: &Spanned<DeValue>, path: &[String], problems: &mut Problems) -> Option<String> {
    match value.get_ref() {
        DeValue::String(s) => Some(s.to_string()),
        _ => mistyped(value, "text", path, problems),
    }
}

fn integer(value: &Spanned<DeValue>, path: &[String], problems: &mut Problems) -> Option<i64> {
    match value.get_ref() {
        DeValue::Integer(n) => match i64::from_str_radix(n.as_str(), n.radix()) {
            Ok(n) => Some(n),
            Err(_) => {
                problems.add(path, format!("{n} is too big"));
                None
            }
        },
        _ => mistyped(value, "a number", path, problems),
    }
}

/// Records "expected X, got Y" and drops the value
pub fn mistyped<T>(
    value: &Spanned<DeValue>,
    expected: &str,
    path: &[String],
    problems: &mut Problems,
) -> Option<T> {
    let message = format!("expected {expected}, got {}", describe(value.get_ref()));
    problems.add(path, message);
    None
}

/// A value as a user would recognise it in a message
pub fn describe(value: &DeValue) -> String {
    match value {
        DeValue::String(s) => format!("'{s}'"),
        DeValue::Integer(n) => n.to_string(),
        DeValue::Float(f) => f.to_string(),
        DeValue::Boolean(b) => b.to_string(),
        DeValue::Datetime(d) => d.to_string(),
        DeValue::Array(_) => "a list".into(),
        DeValue::Table(_) => "a table".into(),
    }
}

fn columns(
    value: &Spanned<DeValue>,
    valid: &[&str],
    path: &[String],
    problems: &mut Problems,
) -> Option<Value> {
    let DeValue::Array(items) = value.get_ref() else {
        return mistyped(value, "a list", path, problems);
    };
    let mut result: Vec<Value> = Vec::new();
    for item in items.iter() {
        let line = problems.line_of(&item.span());
        let name = match item.get_ref() {
            DeValue::String(s) => s.to_string(),
            other => describe(other),
        };
        if !valid.contains(&name.as_str()) {
            let message = super::problems::unknown_message("value", &name, valid.iter().copied());
            problems.add_at(path, line.or(problems.line(path)), message);
        } else if !result.iter().any(|v| v.as_str() == Some(&name)) {
            result.push(Value::String(name));
        }
    }
    (!result.is_empty()).then_some(Value::Array(result))
}

/// Checks the `{name}` placeholders of a description template
fn description_format(
    format: &str,
    counts: &[&str],
    with_children: bool,
    path: &[String],
    problems: &mut Problems,
) -> bool {
    let mut allowed = vec!["description"];
    if with_children {
        allowed.extend_from_slice(counts);
    }
    for name in placeholders(format) {
        if allowed.contains(&name.as_str()) {
            continue;
        }
        if counts.contains(&name.as_str()) {
            problems.add(
                path,
                format!("{{{name}}} only works in format_with_children"),
            );
        } else if WORKSPACE_COUNTS.contains(&name.as_str()) {
            problems.add(
                path,
                format!("{{{name}}} only works in [workspace.description]"),
            );
        } else {
            problems.unknown(path, &name, allowed.iter().copied());
        }
        return false;
    }
    true
}

/// Checks a template's placeholders are among `names` (`""` is `{}`)
fn template_names(format: &str, names: &[&str], path: &[String], problems: &mut Problems) -> bool {
    let written: Vec<String> = names.iter().map(|n| format!("{{{n}}}")).collect();
    for name in placeholders(format) {
        if !names.contains(&name.as_str()) {
            let message = super::problems::unknown_message(
                "placeholder",
                &format!("{{{name}}}"),
                written.iter().map(String::as_str),
            );
            problems.add(path, message);
            return false;
        }
    }
    true
}

/// Records what's wrong with a template's colour markup, if anything
fn markup_ok(format: &str, path: &[String], problems: &mut Problems) -> bool {
    let wrong = crate::markup::Markup::problems(format);
    for message in &wrong {
        problems.add(path, message);
    }
    wrong.is_empty()
}

/// Whether chrono can format with this pattern
fn is_strftime(pattern: &str) -> bool {
    use chrono::format::{Item, StrftimeItems};
    !StrftimeItems::new(pattern).any(|item| matches!(item, Item::Error))
}

/// The names inside `{...}` in a template (`{}` gives an empty name)
pub fn placeholders(format: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = format;
    while let Some(start) = rest.find('{') {
        rest = &rest[start + 1..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if rest[end..].starts_with('}') {
            names.push(rest[..end].to_string());
        }
    }
    names
}

/// A colour setting's value, or `None` with what's wrong recorded
fn color_value(
    value: &Spanned<DeValue>,
    path: &[String],
    problems: &mut Problems,
) -> Option<String> {
    let DeValue::String(color) = value.get_ref() else {
        return mistyped(value, "a color like '#88C0D0'", path, problems);
    };
    if is_color(color) {
        return Some(color.to_string());
    }
    problems.add(path, color_message(color));
    None
}

/// What's wrong with a colour that isn't one, with the closest theme colour
/// name for a typo
pub fn color_message(value: &str) -> String {
    let like_hex = value.starts_with('#');
    match super::closest(value, COLOR_NAMES) {
        Some(close) if !like_hex => {
            format!("unknown color '{value}', did you mean '{close}'?")
        }
        _ => format!("expected a theme color name or a color like '#88C0D0', got '{value}'"),
    }
}

/// Whether a setting can use this as a colour
///
/// Theme colour names, `#RRGGBB` and `#RGB`. (Python also took Rich's colour
/// names, like `bright_red`; dooit v4 only knows theme colours.)
pub fn is_color(value: &str) -> bool {
    COLOR_NAMES.contains(&value) || is_hex(value)
}

pub fn is_hex(value: &str) -> bool {
    value
        .strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

// ---------------- themes ----------------

pub use crate::theme::BUILTIN_THEMES;

/// `[themes.<name>]`: `extends` and any theme colour, as a hex value or
/// another colour name
fn themes(value: &Spanned<DeValue>, path: &[String], problems: &mut Problems) -> Option<Value> {
    let DeValue::Table(table) = value.get_ref() else {
        return mistyped(value, "a table", path, problems);
    };
    let mut result = Table::new();
    for (name_key, theme) in table {
        let name = name_key.get_ref().as_ref();
        let theme_path = with(path, name);
        problems.record(&theme_path, &name_key.span());
        if BUILTIN_THEMES.contains(&name) {
            problems.add(&theme_path, "is a built-in theme, pick another name");
            continue;
        }
        let DeValue::Table(colors) = theme.get_ref() else {
            mistyped::<()>(theme, "a table", &theme_path, problems);
            continue;
        };
        let mut checked = Table::new();
        for (key, color) in colors {
            let key_name = key.get_ref().as_ref();
            let color_path = with(&theme_path, key_name);
            problems.record(&color_path, &key.span());
            if key_name == "extends" {
                if let Some(base) = text(color, &color_path, problems) {
                    checked.insert(key_name.into(), Value::String(base));
                }
                continue;
            }
            if !COLOR_NAMES.contains(&key_name) {
                let valid = std::iter::once("extends").chain(COLOR_NAMES);
                problems.unknown_setting(&color_path, key_name, valid);
                continue;
            }
            if let Some(color) = color_value(color, &color_path, problems) {
                checked.insert(key_name.into(), Value::String(color));
            }
        }
        result.insert(name.into(), Value::Table(checked));
    }
    Some(Value::Table(result))
}

// ---------------- bar ----------------

/// Settings every bar widget takes
pub const BAR_COMMON: &[&str] = &["type", "width", "format", "color", "bg", "bold"];

/// The built-in widget types and their own settings (the names are
/// `bar::WIDGET_TYPES`, which a test keeps in step)
pub const BAR_WIDGETS: &[(&str, &[(&str, Check)])] = &[
    (
        "mode",
        &[(
            "modes",
            Check::Table(&[
                ("normal", MODE_STYLE),
                ("insert", MODE_STYLE),
                ("search", MODE_STYLE),
                ("sort", MODE_STYLE),
                ("confirm", MODE_STYLE),
            ]),
        )],
    ),
    ("spacer", &[]),
    ("clock", &[("time_format", Check::DateFormat)]),
    ("date", &[("date_format", Check::DateFormat)]),
    ("user", &[]),
    ("workspace", &[("no_workspace_text", Check::Markup)]),
    ("text", &[("text", Check::Markup)]),
    ("platform", &[("icon", Check::Bool)]),
    (
        "ticker",
        &[
            ("resume_key", Check::Text),
            ("stop_key", Check::Text),
            ("default_text", Check::Markup),
            ("paused_text", Check::Markup),
        ],
    ),
    (
        "status_icons",
        &[
            ("completed_icon", Check::Markup),
            ("pending_icon", Check::Markup),
            ("overdue_icon", Check::Markup),
        ],
    ),
    ("workspace_progress", &[]),
    (
        "powerline",
        &[("glyph", Check::Choice(POWERLINE_GLYPH_NAMES))],
    ),
    (
        "command",
        &[("run", Check::Text), ("every", Check::Positive)],
    ),
];

/// The modes a `mode` widget can label, in `BAR_WIDGETS` order
pub const MODES: &[&str] = &["normal", "insert", "search", "sort", "confirm"];

pub const POWERLINE_GLYPH_NAMES: &[&str] = &[
    "lower_left_triangle",
    "lower_right_triangle",
    "upper_left_triangle",
    "upper_right_triangle",
    "right_arrow",
    "left_arrow",
    "right_rounded",
    "left_rounded",
    "left_ice",
    "right_ice",
    "left_flame",
    "right_flame",
];

/// Settings a widget type can't do without
const BAR_REQUIRED: &[(&str, &str)] = &[("command", "run"), ("powerline", "glyph")];

const MODE_STYLE: Check = Check::Table(&[
    ("label", Check::Markup),
    ("color", Check::Color),
    ("bg", Check::Color),
    ("bold", Check::Bool),
]);

fn common_check(key: &str) -> Option<&'static Check> {
    Some(match key {
        "type" => &Check::Text,
        "format" => &Check::Format(&[""]),
        "width" => &Check::Positive,
        "color" | "bg" => &Check::Color,
        "bold" => &Check::Bool,
        _ => return None,
    })
}

/// `[[bar]]`: the widgets, left to right
///
/// A bad entry is reported and becomes an empty table, so the entries after
/// it keep their numbers for problems found when the bar is built. A type
/// that isn't built in keeps its common settings checked and the rest as
/// written: `config::bar` reports it unless `config.lua` defines it.
/// `[dashboard] lines`: a list of texts with markup and placeholders
///
/// Unlike other lists, a line with a mistake (bad markup, an unknown
/// placeholder) is reported but kept, shown as well as it can be: losing a
/// whole ASCII-art dashboard to one typo would be worse. Only an item that
/// isn't text is left out.
fn dashboard_lines(
    value: &Spanned<DeValue>,
    path: &[String],
    problems: &mut Problems,
) -> Option<Value> {
    let DeValue::Array(items) = value.get_ref() else {
        return mistyped(value, "a list", path, problems);
    };
    let written: Vec<String> = PLACEHOLDERS.iter().map(|n| format!("{{{n}}}")).collect();
    let mut lines = Vec::new();
    for item in items {
        let line = problems.line_of(&item.span());
        let DeValue::String(text) = item.get_ref() else {
            let message = format!("expected text, got {}", describe(item.get_ref()));
            problems.add_at(path, line, message);
            continue;
        };
        for message in crate::markup::Markup::problems(text) {
            problems.add_at(path, line, message);
        }
        for name in crate::markup::escaped_placeholders(text) {
            if !PLACEHOLDERS.contains(&name) {
                let mut message = super::problems::unknown_message(
                    "placeholder",
                    &format!("{{{name}}}"),
                    written.iter().map(String::as_str),
                );
                message.push_str(" (write {{ for a literal {)");
                problems.add_at(path, line, message);
            }
        }
        lines.push(Value::String(text.to_string()));
    }
    Some(Value::Array(lines))
}

fn bar(value: &Spanned<DeValue>, path: &[String], problems: &mut Problems) -> Option<Value> {
    let DeValue::Array(items) = value.get_ref() else {
        return mistyped(value, "a list", path, problems);
    };
    let mut widgets = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let number = index + 1;
        let widget = bar_widget(item, number, path, problems);
        widgets.push(Value::Table(widget.unwrap_or_default()));
    }
    Some(Value::Array(widgets))
}

fn bar_widget(
    item: &Spanned<DeValue>,
    number: usize,
    path: &[String],
    problems: &mut Problems,
) -> Option<Table> {
    let item_path = vec![format!("bar[{number}]")];
    let line = problems.line_of(&item.span()).or(problems.line(path));
    problems.record_line(&item_path, line);
    let kind = match item.get_ref() {
        DeValue::Table(t) => {
            t.iter()
                .find(|(k, _)| k.get_ref() == "type")
                .and_then(|(_, v)| match v.get_ref() {
                    DeValue::String(s) => Some(s.to_string()),
                    _ => None,
                })
        }
        _ => None,
    };
    let (Some(kind), DeValue::Table(table)) = (kind, item.get_ref()) else {
        problems.add(&item_path, format!("widget {number} needs a 'type'"));
        return None;
    };

    let own = BAR_WIDGETS.iter().find(|(name, _)| *name == kind);
    let mut widget = Table::new();
    for (key, setting) in table {
        let name = key.get_ref().as_ref();
        let setting_path = with(&item_path, name);
        problems.record(&setting_path, &key.span());
        // a spacer's width can be 0: it fills the free space
        if name == "width" && kind == "spacer" {
            match integer(setting, &setting_path, problems) {
                Some(n) if n >= 0 => {
                    widget.insert(name.into(), Value::Integer(n));
                }
                Some(_) => problems.add(&setting_path, "expected 0 or a number above 0"),
                None => {}
            }
            continue;
        }
        if name == "format" && strftime_in_format(&kind, setting) {
            let field = if kind == "clock" { "time" } else { "date" };
            let message = format!(
                "is the text around the {field}, with {{}} for it; \
                 put strftime patterns in '{field}_format'"
            );
            problems.add(&setting_path, message);
            continue;
        }
        let check = common_check(name).or_else(|| {
            own.and_then(|(_, fields)| fields.iter().find(|(f, _)| *f == name))
                .map(|(_, c)| c)
        });
        match (check, own) {
            (Some(check), _) => {
                if let Some(value) = check.check(setting, &setting_path, problems) {
                    widget.insert(name.into(), value);
                }
            }
            (None, Some((_, fields))) => {
                let valid = BAR_COMMON
                    .iter()
                    .copied()
                    .chain(fields.iter().map(|(f, _)| *f));
                problems.unknown_setting(&setting_path, name, valid.collect::<Vec<_>>());
            }
            // a widget from config.lua: its own settings are its business
            (None, None) => {
                widget.insert(name.into(), owned(setting.get_ref()));
            }
        }
    }

    for (required_by, setting) in BAR_REQUIRED {
        if kind == *required_by && !widget.contains_key(*setting) {
            // a bad value was reported already
            let written = table.iter().any(|(k, _)| k.get_ref() == *setting);
            if !written {
                problems.add(
                    &item_path,
                    format!("{kind} widget {number} needs '{setting}'"),
                );
            }
            return None;
        }
    }
    Some(widget)
}

/// `format = "%H:%M"` on a clock or date: Python TOML read it as the time
/// format, dooit v4 says where it goes
fn strftime_in_format(kind: &str, setting: &Spanned<DeValue>) -> bool {
    matches!(kind, "clock" | "date")
        && matches!(setting.get_ref(), DeValue::String(s) if s.contains('%') && !s.contains("{}"))
}

/// A parsed value as a plain `toml` value, as written
pub fn owned(value: &DeValue) -> Value {
    match value {
        DeValue::String(s) => Value::String(s.to_string()),
        DeValue::Integer(n) => i64::from_str_radix(n.as_str(), n.radix())
            .map(Value::Integer)
            .unwrap_or_else(|_| Value::String(n.to_string())),
        DeValue::Float(f) => f
            .as_str()
            .replace('_', "")
            .parse()
            .map(Value::Float)
            .unwrap_or_else(|_| Value::String(f.to_string())),
        DeValue::Boolean(b) => Value::Boolean(*b),
        DeValue::Datetime(d) => Value::Datetime(*d),
        DeValue::Array(items) => Value::Array(items.iter().map(|i| owned(i.get_ref())).collect()),
        DeValue::Table(table) => Value::Table(
            table
                .iter()
                .map(|(k, v)| (k.get_ref().to_string(), owned(v.get_ref())))
                .collect(),
        ),
    }
}
