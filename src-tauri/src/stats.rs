//! Local persistence of finished sessions, crash-recovery heartbeat and today's total.

use std::io::{self, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Days, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

use crate::session::{EndReason, Mode, Running, Session};

const SESSIONS_FILE: &str = "sessions.json";
const HEARTBEAT_FILE: &str = "heartbeat.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Heartbeat {
    started_at: DateTime<Local>,
    mode: Mode,
    at: DateTime<Local>,
}

#[derive(Debug)]
pub struct Stats {
    dir: PathBuf,
    sessions: Vec<Session>,
}

pub(crate) fn to_io<E: std::error::Error + Send + Sync + 'static>(e: E) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e)
}

/// Atomic write: temp file in the same dir, then rename over the target.
pub(crate) fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dir.join(name)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Move a corrupt data file aside as `<name>.bak-<unix secs>`.
pub(crate) fn back_up_corrupt(dir: &Path, name: &str) -> Result<()> {
    let unix = Local::now().timestamp();
    std::fs::rename(dir.join(name), dir.join(format!("{name}.bak-{unix}")))
}

impl Stats {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(SESSIONS_FILE);
        let sessions = match std::fs::read(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
            Ok(bytes) => match serde_json::from_slice::<Vec<Session>>(&bytes) {
                Ok(v) => v,
                Err(_) => {
                    back_up_corrupt(dir, SESSIONS_FILE)?;
                    Vec::new()
                }
            },
        };
        Ok(Self {
            dir: dir.to_path_buf(),
            sessions,
        })
    }

    /// Persist a finished session. Zero/negative-length sessions are dropped.
    pub fn append(&mut self, s: Session) -> Result<()> {
        if s.ended_at <= s.started_at {
            return Ok(());
        }
        let mut next = self.sessions.clone();
        next.push(s);
        let json = serde_json::to_vec_pretty(&next).map_err(to_io)?;
        write_atomic(&self.dir, SESSIONS_FILE, &json)?;
        self.sessions = next;
        Ok(())
    }

    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    /// Sum of overlap of every session (and the running one) with `[local midnight, now]`.
    pub fn today_total(&self, now: DateTime<Local>, running: Option<&Running>) -> Duration {
        let Some(midnight) = local_midnight(now.date_naive()) else {
            return Duration::ZERO;
        };
        self.focus_between(midnight, now, now, running)
    }

    /// Focus time on each of the last 7 local days, oldest first, today last.
    /// Each day is `[its midnight, next midnight)`, cut at `now`; sessions
    /// crossing midnight are split, as in `today_total`.
    pub fn week_totals(&self, now: DateTime<Local>, running: Option<&Running>) -> [Duration; 7] {
        let today = now.date_naive();
        std::array::from_fn(|i| {
            let back = 6 - i as u64;
            let Some(day) = today.checked_sub_days(Days::new(back)) else {
                return Duration::ZERO;
            };
            let start = local_midnight(day);
            let end = day.succ_opt().and_then(local_midnight).map(|e| e.min(now));
            match (start, end) {
                (Some(s), Some(e)) => self.focus_between(s, e, now, running),
                (Some(s), None) => self.focus_between(s, now, now, running),
                _ => Duration::ZERO,
            }
        })
    }

    /// Overlap of finished sessions, plus the running one up to `now`, with `[from, to]`.
    fn focus_between(
        &self,
        from: DateTime<Local>,
        to: DateTime<Local>,
        now: DateTime<Local>,
        running: Option<&Running>,
    ) -> Duration {
        let overlap = |start: DateTime<Local>, end: DateTime<Local>| {
            let (s, e) = (start.max(from), end.min(to));
            (e - s).to_std().unwrap_or(Duration::ZERO)
        };
        let done: Duration = self
            .sessions
            .iter()
            .map(|s| overlap(s.started_at, s.ended_at))
            .sum();
        done + running.map_or(Duration::ZERO, |r| overlap(r.started_at, now))
    }
}

/// Start of a local calendar day (the earliest instant if DST makes it ambiguous).
fn local_midnight(day: NaiveDate) -> Option<DateTime<Local>> {
    day.and_hms_opt(0, 0, 0)
        .and_then(|m| Local.from_local_datetime(&m).earliest())
}

pub fn write_heartbeat(
    dir: &Path,
    started_at: DateTime<Local>,
    mode: Mode,
    now: DateTime<Local>,
) -> Result<()> {
    let hb = Heartbeat {
        started_at,
        mode,
        at: now,
    };
    let json = serde_json::to_vec(&hb).map_err(to_io)?;
    write_atomic(dir, HEARTBEAT_FILE, &json)
}

pub fn clear_heartbeat(dir: &Path) -> Result<()> {
    match std::fs::remove_file(dir.join(HEARTBEAT_FILE)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Turn a leftover heartbeat into an Interrupted session. An unusable
/// (corrupt or zero-length) heartbeat is deleted; one that yields a session is
/// left in place, and the caller clears it once the session is saved.
pub fn recover(dir: &Path) -> Option<Session> {
    let bytes = std::fs::read(dir.join(HEARTBEAT_FILE)).ok()?;
    let session = serde_json::from_slice::<Heartbeat>(&bytes)
        .ok()
        .filter(|hb| hb.at > hb.started_at)
        .map(|hb| Session {
            started_at: hb.started_at,
            ended_at: hb.at,
            mode: hb.mode,
            end_reason: EndReason::Interrupted,
        });
    if session.is_none() {
        let _ = clear_heartbeat(dir);
    }
    session
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration as CD;
    use tempfile::TempDir;

    fn at(h: u32, m: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 1, h, m, 0).unwrap()
    }

    fn sess(start: DateTime<Local>, end: DateTime<Local>) -> Session {
        Session {
            started_at: start,
            ended_at: end,
            mode: Mode::Stopwatch,
            end_reason: EndReason::Stopped,
        }
    }

    fn running(start: DateTime<Local>) -> Running {
        Running {
            mode: Mode::Stopwatch,
            started_at: start,
            elapsed: Duration::ZERO,
            remaining: None,
        }
    }

    #[test]
    fn empty_dir_loads_empty() {
        let d = TempDir::new().unwrap();
        let s = Stats::load(d.path()).unwrap();
        assert!(s.sessions().is_empty());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn append_persists_across_load() {
        let d = TempDir::new().unwrap();
        let mut s = Stats::load(d.path()).unwrap();
        s.append(sess(at(9, 0), at(9, 30))).unwrap();
        s.append(sess(at(10, 0), at(10, 5))).unwrap();
        let again = Stats::load(d.path()).unwrap();
        assert_eq!(again.sessions(), s.sessions());
        assert_eq!(again.sessions().len(), 2);
    }

    #[test]
    fn append_creates_missing_dir() {
        let d = TempDir::new().unwrap();
        let sub = d.path().join("nested").join("app");
        let mut s = Stats::load(&sub).unwrap();
        assert!(!sub.exists());
        s.append(sess(at(9, 0), at(9, 1))).unwrap();
        assert!(sub.join("sessions.json").exists());
    }

    #[test]
    fn append_leaves_no_temp_files() {
        let d = TempDir::new().unwrap();
        let mut s = Stats::load(d.path()).unwrap();
        s.append(sess(at(9, 0), at(9, 1))).unwrap();
        let names: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["sessions.json"]);
    }

    #[test]
    fn zero_length_session_is_not_appended() {
        let d = TempDir::new().unwrap();
        let mut s = Stats::load(d.path()).unwrap();
        s.append(sess(at(9, 0), at(9, 0))).unwrap();
        s.append(sess(at(9, 5), at(9, 0))).unwrap();
        assert!(s.sessions().is_empty());
        assert!(!d.path().join("sessions.json").exists());
    }

    #[test]
    fn today_total_counts_running_session() {
        let d = TempDir::new().unwrap();
        let mut s = Stats::load(d.path()).unwrap();
        s.append(sess(at(9, 0), at(9, 30))).unwrap();
        let r = running(at(10, 0));
        let total = s.today_total(at(10, 15), Some(&r));
        assert_eq!(total, Duration::from_secs(45 * 60));
        assert_eq!(
            s.today_total(at(10, 15), None),
            Duration::from_secs(30 * 60)
        );
    }

    #[test]
    fn session_across_midnight_is_split() {
        let d = TempDir::new().unwrap();
        let mut s = Stats::load(d.path()).unwrap();
        let start = at(23, 50) - CD::days(1);
        let end = at(0, 20);
        s.append(sess(start, end)).unwrap();
        assert_eq!(s.today_total(at(0, 30), None), Duration::from_secs(20 * 60));
    }

    #[test]
    fn running_session_across_midnight_is_split() {
        let s = Stats {
            dir: PathBuf::new(),
            sessions: vec![],
        };
        let r = running(at(23, 50) - CD::days(1));
        assert_eq!(
            s.today_total(at(0, 30), Some(&r)),
            Duration::from_secs(30 * 60)
        );
    }

    #[test]
    fn yesterday_not_counted() {
        let d = TempDir::new().unwrap();
        let mut s = Stats::load(d.path()).unwrap();
        let y = at(9, 0) - CD::days(1);
        s.append(sess(y, y + CD::hours(2))).unwrap();
        assert_eq!(s.today_total(at(12, 0), None), Duration::ZERO);
    }

    fn mins(m: u64) -> Duration {
        Duration::from_secs(m * 60)
    }

    fn mem(sessions: Vec<Session>) -> Stats {
        Stats {
            dir: PathBuf::new(),
            sessions,
        }
    }

    #[test]
    fn week_totals_empty_history() {
        assert_eq!(
            mem(vec![]).week_totals(at(12, 0), None),
            [Duration::ZERO; 7]
        );
    }

    #[test]
    fn week_totals_places_days_oldest_first() {
        let d = |n: i64| CD::days(n);
        let s = mem(vec![
            sess(at(9, 0) - d(6), at(9, 10) - d(6)),
            sess(at(9, 0) - d(2), at(10, 0) - d(2)),
            sess(at(9, 0), at(9, 30)),
            // Older than the window: ignored.
            sess(at(9, 0) - d(7), at(11, 0) - d(7)),
        ]);
        let w = s.week_totals(at(12, 0), Some(&running(at(11, 50))));
        assert_eq!(
            w,
            [
                mins(10),
                Duration::ZERO,
                Duration::ZERO,
                Duration::ZERO,
                mins(60),
                Duration::ZERO,
                mins(40),
            ]
        );
        assert_eq!(w[6], s.today_total(at(12, 0), Some(&running(at(11, 50)))));
    }

    #[test]
    fn week_totals_split_sessions_across_midnight() {
        // 23:40 two days ago -> 00:30 yesterday, and 23:50 yesterday -> 00:20 today.
        let s = mem(vec![
            sess(at(23, 40) - CD::days(2), at(0, 30) - CD::days(1)),
            sess(at(23, 50) - CD::days(1), at(0, 20)),
        ]);
        let w = s.week_totals(at(8, 0), None);
        assert_eq!(w[4], mins(20));
        assert_eq!(w[5], mins(30) + mins(10));
        assert_eq!(w[6], mins(20));
        assert_eq!(w[..4], [Duration::ZERO; 4]);
    }

    #[test]
    fn week_totals_split_running_session_across_midnight() {
        let r = running(at(23, 30) - CD::days(1));
        let w = mem(vec![]).week_totals(at(0, 45), Some(&r));
        assert_eq!(w[5], mins(30));
        assert_eq!(w[6], mins(45));
    }

    #[test]
    fn recover_closes_session_at_heartbeat() {
        let d = TempDir::new().unwrap();
        write_heartbeat(
            d.path(),
            at(9, 0),
            Mode::Countdown { minutes: 25 },
            at(9, 12),
        )
        .unwrap();
        let s = recover(d.path()).unwrap();
        assert_eq!(s.started_at, at(9, 0));
        assert_eq!(s.ended_at, at(9, 12));
        assert_eq!(s.mode, Mode::Countdown { minutes: 25 });
        assert_eq!(s.end_reason, EndReason::Interrupted);
        // Kept until the caller has saved the session.
        assert!(d.path().join("heartbeat.json").exists());
        clear_heartbeat(d.path()).unwrap();
        assert!(recover(d.path()).is_none());
    }

    #[test]
    fn recover_without_heartbeat_is_none() {
        let d = TempDir::new().unwrap();
        assert!(recover(d.path()).is_none());
    }

    #[test]
    fn recover_zero_length_is_none_and_deletes_heartbeat() {
        let d = TempDir::new().unwrap();
        write_heartbeat(d.path(), at(9, 0), Mode::Stopwatch, at(9, 0)).unwrap();
        assert!(recover(d.path()).is_none());
        assert!(!d.path().join("heartbeat.json").exists());
    }

    #[test]
    fn recover_corrupt_heartbeat_is_none_and_deleted() {
        let d = TempDir::new().unwrap();
        std::fs::write(d.path().join("heartbeat.json"), "{nope").unwrap();
        assert!(recover(d.path()).is_none());
        assert!(!d.path().join("heartbeat.json").exists());
    }

    #[test]
    fn clear_heartbeat_ignores_missing() {
        let d = TempDir::new().unwrap();
        clear_heartbeat(d.path()).unwrap();
        write_heartbeat(d.path(), at(9, 0), Mode::Stopwatch, at(9, 1)).unwrap();
        clear_heartbeat(d.path()).unwrap();
        assert!(!d.path().join("heartbeat.json").exists());
    }

    #[test]
    fn heartbeat_file_format() {
        let d = TempDir::new().unwrap();
        write_heartbeat(d.path(), at(9, 0), Mode::Stopwatch, at(9, 1)).unwrap();
        let v: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(d.path().join("heartbeat.json")).unwrap(),
        )
        .unwrap();
        assert!(v["startedAt"].is_string());
        assert!(v["at"].is_string());
        assert_eq!(v["mode"]["kind"], "stopwatch");
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let d = TempDir::new().unwrap();
        std::fs::write(d.path().join("sessions.json"), "not json{").unwrap();
        let s = Stats::load(d.path()).unwrap();
        assert!(s.sessions().is_empty());
        assert!(!d.path().join("sessions.json").exists());
        let baks: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("sessions.json.bak-"))
            .collect();
        assert_eq!(baks.len(), 1);
        let content = std::fs::read_to_string(d.path().join(&baks[0])).unwrap();
        assert_eq!(content, "not json{");
    }

    #[test]
    fn session_serde_round_trip() {
        let s = Session {
            started_at: at(9, 0),
            ended_at: at(9, 25),
            mode: Mode::Countdown { minutes: 25 },
            end_reason: EndReason::Completed,
        };
        let json = serde_json::to_string(&vec![s.clone()]).unwrap();
        let back: Vec<Session> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, vec![s]);
    }
}
