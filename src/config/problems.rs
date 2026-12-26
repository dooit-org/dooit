//! Everything wrong with a config file, as messages for the startup notice
//!
//! Each message names the setting (`general.confirm_delete`, `bar[2].glyph`)
//! and the line where it's written, when known.

use std::collections::HashMap;
use std::path::Path;

use toml::de::{DeTable, DeValue};

use super::closest::closest;
use crate::notify::Notice;

/// The messages for one config file
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Problems {
    /// The file's name, for the notice title ("Problems in config.toml")
    pub file_name: String,
    /// The line each setting of the file is written on, by its path
    lines: HashMap<String, usize>,
    /// In file order (those about the whole file first)
    pub messages: Vec<String>,
    /// The line of each message, to keep them in file order
    message_lines: Vec<Option<usize>>,
}

impl Problems {
    pub fn new(path: Option<&Path>, text: &str) -> Self {
        let file_name = path
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config.toml".into());
        let mut problems = Problems {
            file_name,
            ..Problems::default()
        };
        if let Ok(document) = DeTable::parse(text) {
            let line = |start: usize| text[..start.min(text.len())].matches('\n').count() + 1;
            let mut record = |path: String, start| {
                problems.lines.entry(path).or_insert(line(start));
            };
            walk(document.get_ref(), "", &mut record);
        }
        problems
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// The notice title
    pub fn title(&self) -> String {
        format!("Problems in {}", self.file_name)
    }

    /// Records a problem with the setting at `path`, on the line of the
    /// setting or of the nearest table holding it
    pub fn add(&mut self, path: &str, message: impl AsRef<str>) {
        let mut place = path;
        let line = loop {
            if let Some(line) = self.lines.get(place) {
                break Some(*line);
            }
            match place.rfind(['.', '[']) {
                Some(end) => place = &place[..end],
                None => break None,
            }
        };
        let message = message.as_ref();
        let message = match line {
            Some(line) => format!("{path} (line {line}): {message}"),
            None => format!("{path}: {message}"),
        };
        self.insert(line, message);
    }

    /// A problem about the file as a whole (it couldn't be read or parsed)
    pub fn add_general(&mut self, message: impl Into<String>) {
        self.insert(None, message.into());
    }

    /// After the messages on earlier lines and on the same one
    fn insert(&mut self, line: Option<usize>, message: String) {
        let at = self.message_lines.partition_point(|l| *l <= line);
        self.message_lines.insert(at, line);
        self.messages.insert(at, message);
    }

    /// The startup notice listing every problem, if there are any
    pub fn notice(&self) -> Option<Notice> {
        (!self.is_empty()).then(|| Notice {
            never_again: None,
            title: self.title(),
            messages: self.messages.clone(),
        })
    }
}

/// Calls `record` with the path and start of every key and list item
fn walk(table: &DeTable, path: &str, record: &mut impl FnMut(String, usize)) {
    for (key, value) in table {
        let path = match path {
            "" => key.get_ref().to_string(),
            _ => format!("{path}.{}", key.get_ref()),
        };
        record(path.clone(), key.span().start);
        walk_value(value.get_ref(), &path, record);
    }
}

fn walk_value(value: &DeValue, path: &str, record: &mut impl FnMut(String, usize)) {
    match value {
        DeValue::Table(table) => walk(table, path, record),
        DeValue::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                let path = format!("{path}[{}]", index + 1);
                record(path.clone(), item.span().start);
                walk_value(item.get_ref(), &path, record);
            }
        }
        _ => {}
    }
}

/// `unknown value 'x', did you mean 'y'?`, or the valid values when nothing
/// is close
pub fn unknown_message<'a>(
    what: &str,
    value: &str,
    valid: impl IntoIterator<Item = &'a str> + Clone,
) -> String {
    let mut message = format!("unknown {what} '{value}'");
    match closest(value, valid.clone()) {
        Some(close) => message.push_str(&format!(", did you mean '{close}'?")),
        None => {
            let all: Vec<&str> = valid.into_iter().collect();
            message.push_str(&format!(", expected one of: {}", all.join(", ")));
        }
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_the_setting_and_its_line() {
        let mut problems = Problems::new(None, "a = 1\n[general]\nconfirm_delete = 2\n");
        problems.add("general.confirm_delete", "expected true or false");
        problems.add("general.nope.deeper", "x");
        problems.add("elsewhere", "y");
        assert_eq!(
            problems.messages,
            [
                "elsewhere: y",
                "general.nope.deeper (line 2): x",
                "general.confirm_delete (line 3): expected true or false",
            ]
        );
    }

    #[test]
    fn list_items_have_lines_of_their_own() {
        let mut problems = Problems::new(None, "[[bar]]\ntype = 1\n[[bar]]\ntype = 2\n");
        problems.add("bar[2].type", "x");
        assert_eq!(problems.messages, ["bar[2].type (line 4): x"]);
    }

    #[test]
    fn unknown_values_suggest_or_list() {
        assert_eq!(
            unknown_message("value", "descripton", ["status", "description"]),
            "unknown value 'descripton', did you mean 'description'?"
        );
        assert_eq!(
            unknown_message("value", "zzz", ["left", "right"]),
            "unknown value 'zzz', expected one of: left, right"
        );
    }

    #[test]
    fn problems_are_kept_in_file_order() {
        let mut problems = Problems::new(None, "a = 1\nb = 1\nc = 1\n");
        problems.add("c", "third");
        problems.add("a", "first");
        problems.add_general("whole file");
        assert!(Problems::new(None, "").notice().is_none());
        assert_eq!(
            problems.notice().unwrap().messages,
            ["whole file", "a (line 1): first", "c (line 3): third"]
        );
    }

    #[test]
    fn the_title_names_the_file() {
        let problems = Problems::new(Some(Path::new("/a/other.toml")), "");
        assert_eq!(problems.title(), "Problems in other.toml");
        assert_eq!(Problems::new(None, "").title(), "Problems in config.toml");
    }
}
