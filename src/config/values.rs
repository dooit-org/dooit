//! Setting values that serde checks as it reads them: colours, strftime
//! patterns and templates
//!
//! Each is text that must pass a check (`try_from`); the message says what's
//! wrong and becomes the setting's problem.

use std::ops::Deref;

use serde::Deserialize;

use crate::markup::{Markup, TextStyle, is_color};

/// A theme colour name, `#RRGGBB` or `#RGB`
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Color(pub String);

impl TryFrom<String> for Color {
    type Error = String;
    fn try_from(value: String) -> Result<Self, String> {
        if is_color(&value) {
            return Ok(Color(value));
        }
        Err(format!(
            "expected a theme color name or a color like '#88C0D0', got '{value}'"
        ))
    }
}

impl Deref for Color {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

/// A strftime pattern (`%Y-%m-%d`)
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Strftime(pub String);

impl TryFrom<String> for Strftime {
    type Error = String;
    fn try_from(value: String) -> Result<Self, String> {
        use chrono::format::{Item, StrftimeItems};
        if StrftimeItems::new(&value).any(|item| matches!(item, Item::Error)) {
            return Err(format!(
                "expected a strftime pattern like '%Y-%m-%d', got '{value}'"
            ));
        }
        Ok(Strftime(value))
    }
}

impl Deref for Strftime {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

/// Colour markup whose `{placeholders}` are among `PLACEHOLDERS[SET]`
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Template<const SET: usize>(pub Markup);

/// `{description}` only: items with nothing nested
pub const DESCRIPTION: usize = 0;
/// `format_with_children`: the description and the counts
pub const COUNTS: usize = 1;
/// `{}`, the value (a tag, a bar widget's text)
pub const VALUE: usize = 2;
/// Any text: placeholders aren't read
pub const TEXT: usize = 3;

const PLACEHOLDERS: [&[&str]; 3] = [
    &["description"],
    &[
        "description",
        "done",
        "total",
        "remaining",
        "percent",
        "workspaces",
    ],
    &[""],
];

impl<const SET: usize> TryFrom<String> for Template<SET> {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        let mut wrong = Markup::problems(&text);
        if let Some(names) = PLACEHOLDERS.get(SET) {
            let written: Vec<String> = names.iter().map(|n| format!("{{{n}}}")).collect();
            for name in placeholders(&text) {
                if !names.contains(&name) {
                    let expected = written.join(", ");
                    wrong.push(format!(
                        "unknown placeholder {{{name}}}, expected {expected}"
                    ));
                }
            }
        }
        match wrong.is_empty() {
            true => Ok(Template(Markup::parse(&text))),
            false => Err(wrong.join("; ")),
        }
    }
}

impl<const SET: usize> Deref for Template<SET> {
    type Target = Markup;
    fn deref(&self) -> &Markup {
        &self.0
    }
}

/// The names inside `{...}` in a template (`{}` gives an empty name)
fn placeholders(format: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = format;
    while let Some(start) = rest.find('{') {
        rest = &rest[start + 1..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if rest[end..].starts_with('}') {
            names.push(&rest[..end]);
        }
    }
    names
}

/// The style of a setting's `color`, `bg` and `bold`
pub fn style(color: &Option<Color>, bg: &Option<Color>, bold: Option<bool>) -> TextStyle {
    TextStyle::from_settings(color.as_deref(), bg.as_deref(), bold)
}
