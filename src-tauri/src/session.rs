//! Pure, clock-injected focus session state machine.

use std::time::Duration;

use chrono::{DateTime, Local};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

/// Max time between ticks before we assume sleep/crash.
const MAX_TICK_GAP: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Mode {
    Stopwatch,
    Countdown { minutes: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndReason {
    Stopped,
    Completed,
    /// Sleep or crash.
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub started_at: DateTime<Local>,
    pub ended_at: DateTime<Local>,
    pub mode: Mode,
    pub end_reason: EndReason,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Running {
    pub mode: Mode,
    pub started_at: DateTime<Local>,
    pub elapsed: Duration,
    pub remaining: Option<Duration>,
}

impl Serialize for Running {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("Running", 4)?;
        s.serialize_field("mode", &self.mode)?;
        s.serialize_field("startedAt", &self.started_at)?;
        s.serialize_field("elapsedSecs", &self.elapsed.as_secs())?;
        s.serialize_field("remainingSecs", &self.remaining.map(|d| d.as_secs()))?;
        s.end()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    Idle,
    Running(Running),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlreadyRunning;

impl std::fmt::Display for AlreadyRunning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a session is already running")
    }
}

impl std::error::Error for AlreadyRunning {}

struct Active {
    mode: Mode,
    started_at: DateTime<Local>,
    last_tick: DateTime<Local>,
}

#[derive(Default)]
pub struct SessionManager {
    active: Option<Active>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self { active: None }
    }

    pub fn start(&mut self, mode: Mode, now: DateTime<Local>) -> Result<(), AlreadyRunning> {
        if self.active.is_some() {
            return Err(AlreadyRunning);
        }
        self.active = Some(Active {
            mode,
            started_at: now,
            last_tick: now,
        });
        Ok(())
    }

    pub fn stop(&mut self, now: DateTime<Local>) -> Option<Session> {
        let a = self.active.take()?;
        Some(Session {
            started_at: a.started_at,
            ended_at: now,
            mode: a.mode,
            end_reason: EndReason::Stopped,
        })
    }

    /// Advance the clock. Returns the finished session if this tick ended it.
    pub fn tick(&mut self, now: DateTime<Local>) -> Option<Session> {
        let a = self.active.as_mut()?;
        let gap = (now - a.last_tick).to_std().unwrap_or(Duration::ZERO);
        // Sleep is not focus: a long gap ends the session at the last tick.
        let (ended_at, end_reason) = if gap > MAX_TICK_GAP {
            match deadline(a) {
                Some(d) if a.last_tick >= d => (d, EndReason::Completed),
                Some(d) => (a.last_tick.min(d), EndReason::Interrupted),
                None => (a.last_tick, EndReason::Interrupted),
            }
        } else {
            match deadline(a) {
                Some(d) if now >= d => (d, EndReason::Completed),
                _ => {
                    a.last_tick = now;
                    return None;
                }
            }
        };
        let a = self.active.take()?;
        Some(Session {
            started_at: a.started_at,
            ended_at,
            mode: a.mode,
            end_reason,
        })
    }

    pub fn status(&self, now: DateTime<Local>) -> Status {
        match &self.active {
            None => Status::Idle,
            Some(a) => {
                let elapsed = (now - a.started_at).to_std().unwrap_or(Duration::ZERO);
                let remaining = match a.mode {
                    Mode::Stopwatch => None,
                    Mode::Countdown { minutes } => {
                        Some(countdown_len(minutes).saturating_sub(elapsed))
                    }
                };
                Status::Running(Running {
                    mode: a.mode,
                    started_at: a.started_at,
                    elapsed,
                    remaining,
                })
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.active.is_some()
    }
}

fn countdown_len(minutes: u32) -> Duration {
    Duration::from_secs(u64::from(minutes) * 60)
}

fn deadline(a: &Active) -> Option<DateTime<Local>> {
    match a.mode {
        Mode::Stopwatch => None,
        Mode::Countdown { minutes } => {
            Some(a.started_at + chrono::Duration::minutes(i64::from(minutes)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration as CD, TimeZone};

    fn t0() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap()
    }

    #[test]
    fn start_then_status_counts_up_from_zero() {
        let mut m = SessionManager::new();
        m.start(Mode::Stopwatch, t0()).unwrap();
        assert!(m.is_running());
        match m.status(t0()) {
            Status::Running(r) => {
                assert_eq!(r.elapsed, Duration::ZERO);
                assert_eq!(r.remaining, None);
            }
            Status::Idle => panic!("expected running"),
        }
        match m.status(t0() + CD::seconds(90)) {
            Status::Running(r) => assert_eq!(r.elapsed, Duration::from_secs(90)),
            Status::Idle => panic!("expected running"),
        }
    }

    #[test]
    fn stop_returns_session_with_stopped() {
        let mut m = SessionManager::new();
        m.start(Mode::Stopwatch, t0()).unwrap();
        let end = t0() + CD::minutes(3);
        let s = m.stop(end).unwrap();
        assert_eq!(s.started_at, t0());
        assert_eq!(s.ended_at, end);
        assert_eq!(s.end_reason, EndReason::Stopped);
        assert!(!m.is_running());
        assert_eq!(m.status(end), Status::Idle);
    }

    #[test]
    fn stop_when_idle_is_none() {
        let mut m = SessionManager::new();
        assert!(m.stop(t0()).is_none());
    }

    #[test]
    fn start_twice_errors() {
        let mut m = SessionManager::new();
        m.start(Mode::Stopwatch, t0()).unwrap();
        assert_eq!(m.start(Mode::Stopwatch, t0()), Err(AlreadyRunning));
    }

    #[test]
    fn countdown_completes_exactly_at_deadline() {
        let mut m = SessionManager::new();
        m.start(Mode::Countdown { minutes: 25 }, t0()).unwrap();
        for min in 1..=24 {
            assert!(m.tick(t0() + CD::minutes(min)).is_none());
        }
        let s = m.tick(t0() + CD::minutes(25) + CD::seconds(1)).unwrap();
        assert_eq!(s.ended_at, t0() + CD::minutes(25));
        assert_eq!(s.end_reason, EndReason::Completed);
        assert!(!m.is_running());
    }

    #[test]
    fn countdown_deadline_during_sleep_is_interrupted() {
        let mut m = SessionManager::new();
        m.start(Mode::Countdown { minutes: 25 }, t0()).unwrap();
        for min in 1..=10 {
            assert!(m.tick(t0() + CD::minutes(min)).is_none());
        }
        let s = m.tick(t0() + CD::minutes(60)).unwrap();
        assert_eq!(s.ended_at, t0() + CD::minutes(10));
        assert_eq!(s.end_reason, EndReason::Interrupted);
    }

    #[test]
    fn countdown_status_has_remaining() {
        let mut m = SessionManager::new();
        m.start(Mode::Countdown { minutes: 25 }, t0()).unwrap();
        match m.status(t0() + CD::minutes(10)) {
            Status::Running(r) => {
                assert_eq!(r.remaining, Some(Duration::from_secs(15 * 60)));
                assert_eq!(r.elapsed, Duration::from_secs(10 * 60));
            }
            Status::Idle => panic!("expected running"),
        }
    }

    #[test]
    fn long_gap_ends_session_at_last_tick() {
        let mut m = SessionManager::new();
        m.start(Mode::Stopwatch, t0()).unwrap();
        assert!(m.tick(t0()).is_none());
        assert!(m.tick(t0() + CD::seconds(10)).is_none());
        let s = m.tick(t0() + CD::seconds(10) + CD::minutes(20)).unwrap();
        assert_eq!(s.ended_at, t0() + CD::seconds(10));
        assert_eq!(s.end_reason, EndReason::Interrupted);
        assert!(!m.is_running());
    }

    #[test]
    fn short_gap_keeps_running() {
        let mut m = SessionManager::new();
        m.start(Mode::Stopwatch, t0()).unwrap();
        assert!(m.tick(t0() + CD::minutes(4)).is_none());
        assert!(m.is_running());
    }

    #[test]
    fn status_serializes_for_frontend() {
        let mut m = SessionManager::new();
        m.start(Mode::Countdown { minutes: 25 }, t0()).unwrap();
        let v = serde_json::to_value(m.status(t0() + CD::seconds(5))).unwrap();
        assert_eq!(v["state"], "running");
        assert_eq!(v["mode"]["kind"], "countdown");
        assert_eq!(v["mode"]["minutes"], 25);
        assert_eq!(v["elapsedSecs"], 5);
        assert_eq!(v["remainingSecs"], 25 * 60 - 5);
        assert!(v["startedAt"].is_string());
        let idle = serde_json::to_value(Status::Idle).unwrap();
        assert_eq!(idle["state"], "idle");
    }
}
