//! Bar notifications: a short message that replaces the bar for a second

use chrono::{NaiveDateTime, TimeDelta};
use ratatui::text::Line;

/// How long a notification stays up (decision G)
pub const NOTIFICATION_TIME: TimeDelta = TimeDelta::seconds(1);

/// A notification's kind, which picks its colour
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warning => "warning",
            Level::Error => "error",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Level::Info, Level::Warning, Level::Error]
            .into_iter()
            .find(|l| l.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub level: Level,
    /// Styled text, so parts can be bold like Python's `[b]...[/b]`
    pub message: Line<'static>,
    pub shown_at: NaiveDateTime,
}

impl Notification {
    pub fn is_expired(&self, now: NaiveDateTime) -> bool {
        now - self.shown_at >= NOTIFICATION_TIME
    }
}

/// A message box over the panes that stays until a key is pressed
///
/// For things too long or too important for the one-second bar notification,
/// like the problems found in `config.toml` at startup (Python showed those
/// in a 30-second toast).
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub title: String,
    /// One entry per problem; long ones wrap
    pub messages: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notifications_last_one_second() {
        let shown_at =
            NaiveDateTime::parse_from_str("2026-12-25 10:30:00", "%Y-%m-%d %H:%M:%S").unwrap();
        let n = Notification {
            level: Level::Info,
            message: Line::from("hi"),
            shown_at,
        };
        assert!(!n.is_expired(shown_at + TimeDelta::milliseconds(999)));
        assert!(n.is_expired(shown_at + TimeDelta::seconds(1)));
    }

    #[test]
    fn level_names_round_trip() {
        for level in [Level::Info, Level::Warning, Level::Error] {
            assert_eq!(Level::from_name(level.name()), Some(level));
        }
        assert_eq!(Level::from_name("fatal"), None);
    }
}
