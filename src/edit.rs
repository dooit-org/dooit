//! In-place editing: what is being edited, and turning the typed text into a
//! value to save
//!
//! Each column parses its text the way Python's model inputs do
//! (`dooit/ui/widgets/inputs/model_inputs.py`); the app then saves the value
//! through `App::set_todo_field`, the single save path.

use chrono::{DateTime, Datelike, NaiveDateTime, TimeDelta};

use crate::dateparse::parse_datetime;
use crate::format::TodoColumn;
use crate::input::Input;
use crate::store::{Id, TodoField};
use crate::tree::Node;

/// The item and column being edited
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTarget {
    /// Workspaces only have a description column
    Workspace(Id),
    Todo(Id, TodoColumn),
}

impl EditTarget {
    pub fn node(self) -> Node {
        match self {
            EditTarget::Workspace(id) => Node::Workspace(id),
            EditTarget::Todo(id, _) => Node::Todo(id),
        }
    }
}

/// An edit in progress
#[derive(Clone, Debug, PartialEq)]
pub struct Editing {
    pub target: EditTarget,
    pub input: Input,
}

impl Editing {
    /// Whether this edit is of `node`'s `column` (always the description for
    /// workspaces)
    pub fn is_editing(&self, node: Node, column: TodoColumn) -> bool {
        match self.target {
            EditTarget::Workspace(id) => {
                node == Node::Workspace(id) && column == TodoColumn::Description
            }
            EditTarget::Todo(id, c) => node == Node::Todo(id) && column == c,
        }
    }
}

/// The value to save for a todo column's typed text
///
/// `Ok(None)` keeps the old value (an invalid due date); `Err` is a message
/// for an error notification. `text` is already trimmed. `now` fills in the
/// parts of a due date that aren't typed (today, at 00:00).
pub fn parse_todo_input(
    column: TodoColumn,
    text: &str,
    now: NaiveDateTime,
) -> Result<Option<TodoField>, String> {
    let field = match column {
        TodoColumn::Description => TodoField::Description(text.to_string()),
        TodoColumn::Due if text.is_empty() => TodoField::Due(None),
        TodoColumn::Due => {
            let today = now.date().and_hms_opt(0, 0, 0).unwrap_or(now);
            match parse_datetime(text, today) {
                Some(due) => TodoField::Due(Some(due)),
                None => return Ok(None),
            }
        }
        TodoColumn::Recurrence if text.is_empty() => TodoField::Recurrence(None),
        TodoColumn::Recurrence => TodoField::Recurrence(Some(parse_recurrence(text)?)),
        TodoColumn::Effort => TodoField::Effort(parse_int(text, "Effort")?),
        // Python clamps urgency to 1-4 whenever a todo is saved
        TodoColumn::Urgency => TodoField::Urgency(parse_int(text, "Urgency")?.clamp(1, 4)),
        TodoColumn::Status => TodoField::Pending(!is_completed_text(text)),
    };
    Ok(Some(field))
}

/// A whole number, with empty meaning 0
fn parse_int(text: &str, name: &str) -> Result<i64, String> {
    if text.is_empty() {
        return Ok(0);
    }
    text.parse()
        .map_err(|_| format!("{name} must be a whole number"))
}

/// The status editor shows `x` for completed; Python also took `COMPLETED`
fn is_completed_text(text: &str) -> bool {
    text.eq_ignore_ascii_case("x") || text.eq_ignore_ascii_case("completed")
}

/// `Nm`, `Nh`, `Nd` or `Nw`
pub fn parse_recurrence(text: &str) -> Result<TimeDelta, String> {
    const INVALID: &str = "Invalid recurrence format";
    let unit = text.chars().last().ok_or(INVALID)?;
    let count = &text[..text.len() - unit.len_utf8()];
    if count.is_empty() || !count.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID.into());
    }
    let count: i64 = count.parse().map_err(|_| "Recurrence is too long")?;
    let delta = match unit {
        'm' => TimeDelta::try_minutes(count),
        'h' => TimeDelta::try_hours(count),
        'd' => TimeDelta::try_days(count),
        'w' => TimeDelta::try_weeks(count),
        _ => return Err(INVALID.into()),
    };
    // It's stored as a date counted from 1970, which Python can't take past 9999
    let epoch = DateTime::UNIX_EPOCH.naive_utc();
    delta
        .filter(|&d| {
            epoch
                .checked_add_signed(d)
                .is_some_and(|dt| dt.year() <= 9999)
        })
        .ok_or_else(|| "Recurrence is too long".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-12-25 10:30:00", "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn at(value: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").unwrap()
    }

    fn parse(column: TodoColumn, text: &str) -> Result<Option<TodoField>, String> {
        parse_todo_input(column, text, now())
    }

    #[test]
    fn recurrence_units() {
        assert_eq!(parse_recurrence("10m"), Ok(TimeDelta::minutes(10)));
        assert_eq!(parse_recurrence("5h"), Ok(TimeDelta::hours(5)));
        assert_eq!(parse_recurrence("3d"), Ok(TimeDelta::days(3)));
        assert_eq!(parse_recurrence("2w"), Ok(TimeDelta::weeks(2)));
        for bad in ["", "d", "1", "1y", "1.5d", "-1d", "1 d", "w2"] {
            assert_eq!(
                parse_recurrence(bad),
                Err("Invalid recurrence format".into()),
                "{bad:?}"
            );
        }
        assert_eq!(
            parse_recurrence("999999999w"),
            Err("Recurrence is too long".into())
        );
        assert_eq!(
            parse_recurrence("99999999999999999999w"),
            Err("Recurrence is too long".into())
        );
    }

    #[test]
    fn due_dates_default_to_today_at_midnight() {
        assert_eq!(
            parse(TodoColumn::Due, "31 jan"),
            Ok(Some(TodoField::Due(Some(at("2026-01-31 00:00")))))
        );
        assert_eq!(
            parse(TodoColumn::Due, "5pm"),
            Ok(Some(TodoField::Due(Some(at("2026-12-25 17:00")))))
        );
        assert_eq!(
            parse(TodoColumn::Due, "2027-01-31 14:30"),
            Ok(Some(TodoField::Due(Some(at("2027-01-31 14:30")))))
        );
    }

    #[test]
    fn empty_due_clears_and_invalid_due_keeps_the_old_value() {
        assert_eq!(parse(TodoColumn::Due, ""), Ok(Some(TodoField::Due(None))));
        assert_eq!(parse(TodoColumn::Due, "tomorrow"), Ok(None));
        assert_eq!(parse(TodoColumn::Due, "31 feb"), Ok(None));
    }

    #[test]
    fn other_columns() {
        assert_eq!(
            parse(TodoColumn::Description, "Buy [b]milk[/b]"),
            Ok(Some(TodoField::Description("Buy [b]milk[/b]".into())))
        );
        assert_eq!(
            parse(TodoColumn::Recurrence, ""),
            Ok(Some(TodoField::Recurrence(None)))
        );
        assert_eq!(
            parse(TodoColumn::Recurrence, "1x"),
            Err("Invalid recurrence format".into())
        );
        assert_eq!(
            parse(TodoColumn::Effort, ""),
            Ok(Some(TodoField::Effort(0)))
        );
        assert_eq!(
            parse(TodoColumn::Effort, "-3"),
            Ok(Some(TodoField::Effort(-3)))
        );
        assert_eq!(
            parse(TodoColumn::Effort, "lots"),
            Err("Effort must be a whole number".into())
        );
        assert_eq!(
            parse(TodoColumn::Urgency, "9"),
            Ok(Some(TodoField::Urgency(4)))
        );
        assert_eq!(
            parse(TodoColumn::Urgency, ""),
            Ok(Some(TodoField::Urgency(1)))
        );
        assert_eq!(
            parse(TodoColumn::Status, "x"),
            Ok(Some(TodoField::Pending(false)))
        );
        assert_eq!(
            parse(TodoColumn::Status, "o"),
            Ok(Some(TodoField::Pending(true)))
        );
    }
}
