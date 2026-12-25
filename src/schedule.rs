//! Running something every so often, and notifying its errors once
//!
//! Shared by `dooit.every` timers, Lua bar widgets and `command` bar widgets.

use chrono::{NaiveDateTime, TimeDelta};

/// When something run at an interval runs next
#[derive(Debug, Default)]
pub struct Every {
    /// `None` until it first runs, which is right away
    pub next: Option<NaiveDateTime>,
}

impl Every {
    /// Whether it's due at `now`; if so, it runs next `every` from now
    ///
    /// A clock set back doesn't hold it up for longer than `every` (it runs
    /// now), and one that fell behind runs once, not once per missed turn.
    pub fn due(&mut self, now: NaiveDateTime, every: TimeDelta) -> bool {
        let due = self
            .next
            .is_none_or(|next| now >= next || next - now > every);
        if due {
            self.next = Some(now + every);
        }
        due
    }
}

/// The last error notified, so one that repeats on every run shows once
#[derive(Debug, Default)]
pub struct LastError(Option<String>);

impl LastError {
    /// Records how a run went; the error to notify, if it's a new one
    pub fn check(&mut self, error: Option<String>) -> Option<String> {
        if error == self.0 {
            return None;
        }
        self.0.clone_from(&error);
        error
    }
}

/// A bar widget's runs (Lua and `command` widgets), kept by its index in
/// `App::bar`
#[derive(Debug, Default)]
pub struct WidgetRun {
    pub every: Every,
    /// A Lua widget without an interval has run (at startup)
    pub started: bool,
    /// A `command` widget's command is still running
    pub running: bool,
    pub last_error: LastError,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> NaiveDateTime {
        NaiveDateTime::default() + TimeDelta::seconds(secs)
    }

    #[test]
    fn runs_at_once_then_every_interval() {
        let every = TimeDelta::seconds(10);
        let mut schedule = Every::default();
        assert!(schedule.due(at(100), every));
        assert!(!schedule.due(at(109), every));
        assert!(schedule.due(at(110), every));
        // fell far behind: runs once
        assert!(schedule.due(at(200), every));
        assert!(!schedule.due(at(201), every));
        // the clock set back an hour: runs now, not in an hour
        assert!(schedule.due(at(200 - 3600), every));
    }

    #[test]
    fn an_error_is_notified_once_until_it_changes() {
        let mut last = LastError::default();
        assert_eq!(last.check(Some("a".into())), Some("a".into()));
        assert_eq!(last.check(Some("a".into())), None);
        assert_eq!(last.check(None), None);
        assert_eq!(last.check(Some("a".into())), Some("a".into()));
        assert_eq!(last.check(Some("b".into())), Some("b".into()));
    }
}
