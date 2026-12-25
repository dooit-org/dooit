//! Everything wrong with a config file, as messages for the startup notice
//!
//! Each message names the setting (`general.confirm_delete`), the line where
//! it's written when known, and what's wrong, with the closest valid value
//! for a typo. Same wording as the Python TOML loader.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use super::closest::closest;
use crate::notify::Notice;

/// The messages for one config file
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Problems {
    /// The file's name, for the notice title ("Problems in config.toml")
    pub file_name: String,
    /// The file's text, to turn byte offsets into line numbers
    text: String,
    /// The line each setting was written on, recorded while validating, so
    /// problems found later (an unknown action when keys are bound) still
    /// say where the setting is
    lines: HashMap<Vec<String>, usize>,
    pub messages: Vec<String>,
    /// The line of each message, to list them in file order
    message_lines: Vec<Option<usize>>,
}

impl Problems {
    pub fn new(path: Option<&Path>, text: &str) -> Self {
        let file_name = path
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config.toml".into());
        Problems {
            file_name,
            text: text.to_string(),
            lines: HashMap::new(),
            messages: Vec::new(),
            message_lines: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// The notice title
    pub fn title(&self) -> String {
        format!("Problems in {}", self.file_name)
    }

    /// The 1-based line a byte offset of the file is on
    pub fn line_of(&self, span: &Range<usize>) -> Option<usize> {
        if span.start > self.text.len() || (span.start == 0 && span.end == 0) {
            return None;
        }
        let before = self.text.get(..span.start)?;
        Some(before.matches('\n').count() + 1)
    }

    /// Remembers where the setting at `path` is written
    pub fn record(&mut self, path: &[String], span: &Range<usize>) {
        if let Some(line) = self.line_of(span) {
            self.lines.entry(path.to_vec()).or_insert(line);
        }
    }

    /// Remembers the line of something with no span of its own (a list
    /// item), for problems found later
    pub fn record_line(&mut self, path: &[String], line: Option<usize>) {
        if let Some(line) = line {
            self.lines.entry(path.to_vec()).or_insert(line);
        }
    }

    /// The line the setting at `path` is written on, if known
    pub fn line(&self, path: &[String]) -> Option<usize> {
        self.lines.get(path).copied()
    }

    /// Records a problem with the setting at `path` (`["general", "x"]`)
    pub fn add(&mut self, path: &[String], message: impl AsRef<str>) {
        self.add_at(path, self.line(path), message);
    }

    /// Records a problem, on a line other than the setting's own (a list item)
    pub fn add_at(&mut self, path: &[String], line: Option<usize>, message: impl AsRef<str>) {
        let mut place = path.join(".");
        if let Some(line) = line {
            place.push_str(&format!(" (line {line})"));
        }
        let message = message.as_ref();
        self.messages.push(if place.is_empty() {
            message.to_string()
        } else {
            format!("{place}: {message}")
        });
        self.message_lines.push(line);
    }

    /// Records a value that isn't one of `valid`, suggesting the closest
    pub fn unknown<'a>(
        &mut self,
        path: &[String],
        value: &str,
        valid: impl IntoIterator<Item = &'a str> + Clone,
    ) {
        self.add(path, unknown_message("value", value, valid));
    }

    /// Records a setting name that doesn't exist where it's written
    pub fn unknown_setting<'a>(
        &mut self,
        path: &[String],
        name: &str,
        valid: impl IntoIterator<Item = &'a str> + Clone,
    ) {
        self.add(path, unknown_message("setting", name, valid));
    }

    /// The startup notice listing every problem in file order, if there
    /// are any
    pub fn notice(&self) -> Option<Notice> {
        let mut ordered: Vec<(Option<usize>, &String)> = self
            .message_lines
            .iter()
            .copied()
            .zip(&self.messages)
            .collect();
        // stable: problems on one line (or with none) keep the order found
        ordered.sort_by_key(|(line, _)| *line);
        (!self.is_empty()).then(|| Notice {
            title: self.title(),
            messages: ordered.into_iter().map(|(_, m)| m.clone()).collect(),
        })
    }

    /// A problem about the file as a whole (it couldn't be read or parsed)
    pub fn add_general(&mut self, message: impl Into<String>) {
        self.messages.push(message.into());
        self.message_lines.push(None);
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

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn messages_name_the_setting_and_line() {
        let mut problems = Problems::new(None, "a\nb\nc");
        let setting = path(&["general", "confirm_delete"]);
        problems.record(&setting, &(2..3));
        problems.add(&setting, "expected true or false");
        assert_eq!(
            problems.messages,
            ["general.confirm_delete (line 2): expected true or false"]
        );
    }

    #[test]
    fn unknown_values_suggest_or_list() {
        let mut problems = Problems::new(None, "");
        problems.unknown(&path(&["x"]), "descripton", ["status", "description"]);
        problems.unknown(&path(&["y"]), "zzz", ["left", "right"]);
        assert_eq!(
            problems.messages,
            [
                "x: unknown value 'descripton', did you mean 'description'?",
                "y: unknown value 'zzz', expected one of: left, right",
            ]
        );
    }

    #[test]
    fn the_notice_lists_problems_in_file_order() {
        let mut problems = Problems::new(None, "a\nb\nc");
        problems.add_at(&path(&["c"]), Some(3), "third");
        problems.add_at(&path(&["a"]), Some(1), "first");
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
