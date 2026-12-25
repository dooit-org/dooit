//! What the right pane shows while no workspace is highlighted
//!
//! `[dashboard] lines` are colour markup with live placeholders, filled every
//! time the dashboard is drawn, so the counts are never stale. Drawing (and
//! wrapping) is `ui::dashboard`'s job; this module only says what to draw.
//!
//! Each entry of `lines` is one block. A multi-line entry (a TOML multi-line
//! string, for ASCII art) keeps its shape: its lines share a left edge, and
//! `align` places the block as a whole. A single-line entry wraps when the
//! pane is too narrow, its wrapped lines also sharing a left edge, as in the
//! Python version.

use chrono::NaiveDateTime;

use serde::Deserialize;
use strum::VariantNames;

use crate::config::Problems;
use crate::config::problems::unknown_message;
use crate::config::values::Strftime;
use crate::format::strftime;
use crate::markup::Markup;
use crate::store::Store;

/// The placeholders a line can use
pub const PLACEHOLDERS: [&str; 6] = [
    "due_today",
    "overdue",
    "pending",
    "completed",
    "total",
    "date",
];

/// Where each block sits across the pane
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, VariantNames)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    /// The column a block `width` wide starts at in a pane `room` wide;
    /// negative when the block is wider and gets cut on the left
    pub fn offset(self, room: usize, width: usize) -> i32 {
        let spare = room as i32 - width as i32;
        match self {
            Align::Left => 0,
            // the odd spare column goes on the right, as Textual centres
            Align::Center => spare.div_euclid(2),
            Align::Right => spare,
        }
    }
}

/// The `[dashboard]` settings
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dashboard {
    /// One entry per block, as written (markup and placeholders unread)
    pub lines: Vec<String>,
    pub align: Align,
    /// `{date}`'s strftime pattern
    pub date_format: Strftime,
}

impl Dashboard {
    /// Reports mistakes in `lines` (bad markup, unknown placeholders)
    ///
    /// A line with a mistake is kept, shown as well as it can be: losing a
    /// whole ASCII-art dashboard to one typo would be worse.
    pub fn check(&self, problems: &mut Problems) {
        let written: Vec<String> = PLACEHOLDERS.iter().map(|n| format!("{{{n}}}")).collect();
        for (index, text) in self.lines.iter().enumerate() {
            let path = format!("dashboard.lines[{}]", index + 1);
            for message in Markup::problems(text) {
                problems.add(&path, message);
            }
            for name in crate::markup::escaped_placeholders(text) {
                if !PLACEHOLDERS.contains(&name) {
                    let written = written.iter().map(String::as_str);
                    let message = unknown_message("placeholder", &format!("{{{name}}}"), written);
                    problems.add(&path, format!("{message} (write {{{{ for a literal {{)"));
                }
            }
        }
    }
}

/// One block of the dashboard, ready to lay out
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub lines: Vec<Markup>,
    /// A multi-line entry: never wrapped, cut at the pane's edges instead,
    /// so ASCII art keeps its shape
    pub keep_shape: bool,
}

impl Entry {
    /// An entry from styled text; a newline in it makes it keep its shape
    pub fn new(markup: &Markup) -> Entry {
        let lines = markup.lines();
        Entry {
            keep_shape: lines.len() > 1,
            lines,
        }
    }
}

impl Dashboard {
    /// The blocks to draw now: markup read and placeholders filled with the
    /// current counts. An unknown placeholder stays as written.
    pub fn entries(&self, store: &Store, now: NaiveDateTime) -> Vec<Entry> {
        let stats = Stats::count(store, now);
        let date = strftime(now, &self.date_format);
        let value = |name: &str| -> Option<Markup> {
            let text = match name {
                "due_today" => stats.due_today.to_string(),
                "overdue" => stats.overdue.to_string(),
                "pending" => stats.pending.to_string(),
                "completed" => stats.completed.to_string(),
                "total" => stats.total.to_string(),
                "date" => date.clone(),
                _ => return None,
            };
            Some(Markup::plain(text))
        };
        self.lines
            .iter()
            .map(|line| Entry::new(&Markup::parse(line).fill_escaped(value)))
            .collect()
    }
}

/// Counts over every todo, at any depth, in every workspace
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Pending and due some time today (overdue ones from earlier today
    /// included), like dooit-extras' "Tasks pending today"
    pub due_today: usize,
    /// Pending and past due
    pub overdue: usize,
    /// Not completed, overdue ones included
    pub pending: usize,
    pub completed: usize,
    pub total: usize,
}

impl Stats {
    pub fn count(store: &Store, now: NaiveDateTime) -> Stats {
        let mut stats = Stats::default();
        for todo in store.todos() {
            stats.total += 1;
            if !todo.pending {
                stats.completed += 1;
                continue;
            }
            stats.pending += 1;
            if todo.is_overdue(now) {
                stats.overdue += 1;
            }
            if todo.due.is_some_and(|due| due.date() == now.date()) {
                stats.due_today += 1;
            }
        }
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{TodoField, TodoParent};

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
    }

    fn store() -> Store {
        let mut store = Store::open_in_memory().unwrap();
        let ws = store.add_workspace(None, "Work").unwrap();
        let other = store.add_workspace(None, "Home").unwrap();
        let add = |store: &mut Store, parent, due: Option<&str>, pending: bool| {
            let id = store.add_todo(parent, "t").unwrap();
            store
                .set_todo_field(id, TodoField::Due(due.map(at)))
                .unwrap();
            store
                .set_todo_field(id, TodoField::Pending(pending))
                .unwrap();
            id
        };
        // due later today, due earlier today (overdue), overdue yesterday
        let parent = add(
            &mut store,
            TodoParent::Workspace(ws),
            Some("2026-12-25 18:00"),
            true,
        );
        add(
            &mut store,
            TodoParent::Todo(parent),
            Some("2026-12-25 08:00"),
            true,
        );
        add(
            &mut store,
            TodoParent::Workspace(other),
            Some("2026-12-24 08:00"),
            true,
        );
        // completed today, pending with no date, completed with none
        add(
            &mut store,
            TodoParent::Workspace(other),
            Some("2026-12-25 18:00"),
            false,
        );
        add(&mut store, TodoParent::Workspace(ws), None, true);
        add(&mut store, TodoParent::Workspace(ws), None, false);
        store
    }

    #[test]
    fn counts_cover_every_todo_at_any_depth() {
        let stats = Stats::count(&store(), at("2026-12-25 10:30"));
        assert_eq!(
            stats,
            Stats {
                due_today: 2,
                overdue: 2,
                pending: 4,
                completed: 2,
                total: 6,
            }
        );
    }

    #[test]
    fn placeholders_are_filled_each_time() {
        let mut store = store();
        let dashboard = Dashboard {
            lines: vec![
                "[green]{due_today}[/] {overdue} {pending}/{total} {completed} {date} {{x}} {nope}"
                    .into(),
            ],
            ..crate::config::defaults().dashboard.clone()
        };
        let now = at("2026-12-25 10:30");
        let text = |store: &Store| dashboard.entries(store, now)[0].lines[0].text();
        assert_eq!(text(&store), "2 2 4/6 2 Friday, 25 Dec {x} {nope}");

        let ws = store.workspaces().next().unwrap().id;
        let id = store.add_todo(TodoParent::Workspace(ws), "n").unwrap();
        store
            .set_todo_field(id, TodoField::Due(Some(at("2026-12-25 23:00"))))
            .unwrap();
        assert_eq!(text(&store), "3 2 5/7 2 Friday, 25 Dec {x} {nope}");
        let entry = &dashboard.entries(&store, now)[0];
        assert_eq!(entry.lines[0].pieces[0].style.fg.as_deref(), Some("green"));
    }

    #[test]
    fn multi_line_entries_keep_their_shape() {
        let dashboard = Dashboard {
            // a backslash right before a tag is doubled, as in Rich
            lines: vec!["one".into(), " /\\\n[red]/__\\\\[/]\n".into()],
            ..crate::config::defaults().dashboard.clone()
        };
        let entries = dashboard.entries(&store(), at("2026-12-25 10:30"));
        assert!(!entries[0].keep_shape);
        assert!(entries[1].keep_shape);
        let lines: Vec<String> = entries[1].lines.iter().map(Markup::text).collect();
        assert_eq!(lines, [" /\\", "/__\\", ""]);
    }

    #[test]
    fn blocks_are_placed_by_align() {
        assert_eq!(Align::Left.offset(10, 4), 0);
        assert_eq!(Align::Center.offset(10, 4), 3);
        assert_eq!(Align::Center.offset(10, 5), 2);
        assert_eq!(Align::Right.offset(10, 4), 6);
        // wider than the pane: cut on the left by as much as the alignment says
        assert_eq!(Align::Left.offset(10, 15), 0);
        assert_eq!(Align::Center.offset(10, 15), -3);
        assert_eq!(Align::Right.offset(10, 15), -5);
    }
}
