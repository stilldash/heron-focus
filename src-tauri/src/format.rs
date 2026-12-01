//! Pure formatting of durations and user-facing copy.

use std::time::Duration;

use crate::session::{Mode, Running};

pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

pub fn minutes_label(d: Duration) -> String {
    let mins = d.as_secs() / 60;
    if mins == 0 {
        "less than a min".to_string()
    } else if mins < 60 {
        format!("{mins} min")
    } else if mins.is_multiple_of(60) {
        format!("{} h", mins / 60)
    } else {
        format!("{} h {} min", mins / 60, mins % 60)
    }
}

pub fn toast_text(app: &str, status: &Running) -> String {
    match status.mode {
        Mode::Stopwatch => format!(
            "{app} closed — you're in focus · {} in",
            minutes_label(status.elapsed)
        ),
        Mode::Countdown { .. } => format!(
            "{app} closed — you're in focus · {} left",
            minutes_label(status.remaining.unwrap_or_default())
        ),
    }
}

/// A day's total for the week chart tooltip: "0 min" when nothing was recorded.
pub fn day_label(d: Duration) -> String {
    if d.is_zero() {
        "0 min".to_string()
    } else {
        minutes_label(d)
    }
}

pub fn total_label(d: Duration) -> String {
    if d.as_secs() < 60 {
        "Today: 0 min".to_string()
    } else {
        format!("Today: {}", minutes_label(d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn running(mode: Mode, elapsed: Duration, remaining: Option<Duration>) -> Running {
        Running {
            mode,
            started_at: Local::now(),
            elapsed,
            remaining,
        }
    }

    #[test]
    fn clock_formats() {
        assert_eq!(clock(secs(0)), "0:00");
        assert_eq!(clock(secs(65)), "1:05");
        assert_eq!(clock(secs(545)), "9:05");
        assert_eq!(clock(secs(3723)), "1:02:03");
    }

    #[test]
    fn minutes_label_formats() {
        assert_eq!(minutes_label(secs(30)), "less than a min");
        assert_eq!(minutes_label(secs(23 * 60 + 59)), "23 min");
        assert_eq!(minutes_label(secs(60 * 60)), "1 h");
        assert_eq!(minutes_label(secs(80 * 60)), "1 h 20 min");
        assert_eq!(minutes_label(secs(120 * 60)), "2 h");
    }

    #[test]
    fn toast_stopwatch() {
        let r = running(Mode::Stopwatch, secs(23 * 60), None);
        assert_eq!(
            toast_text("Calculator", &r),
            "Calculator closed — you're in focus · 23 min in"
        );
    }

    #[test]
    fn toast_countdown() {
        let r = running(
            Mode::Countdown { minutes: 25 },
            secs(750),
            Some(secs(12 * 60 + 30)),
        );
        assert_eq!(
            toast_text("Calculator", &r),
            "Calculator closed — you're in focus · 12 min left"
        );
    }

    #[test]
    fn total_labels() {
        assert_eq!(total_label(secs(0)), "Today: 0 min");
        assert_eq!(total_label(secs(90 * 60)), "Today: 1 h 30 min");
    }
}
