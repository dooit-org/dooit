//! The ticker widget's stopwatch
//!
//! dooit-extras' `Ticker` counter: the resume key starts it (or carries on
//! after a pause), the stop key pauses it, and stopping it again while paused
//! resets it. Times come from the caller (`App` passes its clock), so tests
//! can drive it with a fixed clock.

use std::time::Duration;

use chrono::{NaiveDateTime, TimeDelta};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stopwatch {
    /// When the current run began, while it's running
    running_since: Option<NaiveDateTime>,
    /// Time counted by earlier runs
    counted: TimeDelta,
    /// Whether it has been started since the last reset
    started: bool,
}

/// What the stopwatch is doing
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Never started, or reset
    Idle,
    Paused,
    Running,
}

impl Stopwatch {
    /// Starts it, or carries on after a pause; does nothing while running
    pub fn resume(&mut self, now: NaiveDateTime) {
        self.started = true;
        if self.running_since.is_none() {
            self.running_since = Some(now);
        }
    }

    /// Pauses it; when it isn't running, resets it
    pub fn stop(&mut self, now: NaiveDateTime) {
        match self.running_since.take() {
            Some(since) => self.counted += (now - since).max(TimeDelta::zero()),
            None => *self = Stopwatch::default(),
        }
    }

    pub fn state(&self) -> State {
        match (self.started, self.running_since) {
            (_, Some(_)) => State::Running,
            (true, None) => State::Paused,
            (false, None) => State::Idle,
        }
    }

    /// The time counted so far
    pub fn elapsed(&self, now: NaiveDateTime) -> TimeDelta {
        let current = self.running_since.map_or(TimeDelta::zero(), |since| {
            (now - since).max(TimeDelta::zero())
        });
        self.counted + current
    }

    /// How long until the shown time changes, while running
    pub fn next_change(&self, now: NaiveDateTime) -> Option<Duration> {
        self.running_since?;
        let millis = self.elapsed(now).num_milliseconds().rem_euclid(1000);
        Some(Duration::from_millis((1000 - millis) as u64))
    }
}

/// `1h 2m 3s`, leaving out hours and minutes when they're zero (`5s`,
/// `1h 5s`), as dooit-extras did
pub fn hms(elapsed: TimeDelta) -> String {
    let total = elapsed.num_seconds().max(0);
    let (hours, minutes, seconds) = (total / 3600, total % 3600 / 60, total % 60);
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if minutes > 0 {
        parts.push(format!("{minutes}m"));
    }
    parts.push(format!("{seconds}s"));
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-12-25 10:00:00", "%Y-%m-%d %H:%M:%S").unwrap()
            + TimeDelta::milliseconds(seconds)
    }

    #[test]
    fn resume_stop_and_reset() {
        let mut watch = Stopwatch::default();
        assert_eq!(watch.state(), State::Idle);
        watch.resume(at(0));
        assert_eq!(watch.state(), State::Running);
        assert_eq!(watch.elapsed(at(2500)), TimeDelta::milliseconds(2500));

        // resuming while running changes nothing
        watch.resume(at(1000));
        assert_eq!(watch.elapsed(at(2500)), TimeDelta::milliseconds(2500));

        watch.stop(at(3000));
        assert_eq!(watch.state(), State::Paused);
        assert_eq!(watch.elapsed(at(9000)), TimeDelta::seconds(3));

        // a pause doesn't count
        watch.resume(at(10_000));
        assert_eq!(watch.elapsed(at(11_000)), TimeDelta::seconds(4));
        watch.stop(at(11_000));

        // stopping while paused resets
        watch.stop(at(12_000));
        assert_eq!(watch.state(), State::Idle);
        assert_eq!(watch.elapsed(at(20_000)), TimeDelta::zero());
    }

    #[test]
    fn the_next_change_is_at_the_next_whole_second() {
        let mut watch = Stopwatch::default();
        assert_eq!(watch.next_change(at(0)), None);
        watch.resume(at(0));
        assert_eq!(
            watch.next_change(at(1300)),
            Some(Duration::from_millis(700))
        );
        assert_eq!(
            watch.next_change(at(2000)),
            Some(Duration::from_millis(1000))
        );
        watch.stop(at(2000));
        assert_eq!(watch.next_change(at(3000)), None);
    }

    #[test]
    fn hours_and_minutes_show_once_they_count() {
        assert_eq!(hms(TimeDelta::zero()), "0s");
        assert_eq!(hms(TimeDelta::milliseconds(59_999)), "59s");
        assert_eq!(hms(TimeDelta::seconds(61)), "1m 1s");
        assert_eq!(hms(TimeDelta::seconds(3605)), "1h 5s");
        assert_eq!(hms(TimeDelta::seconds(3725)), "1h 2m 5s");
    }
}
