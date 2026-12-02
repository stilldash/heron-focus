//! Local persistence of finished sessions, crash-recovery heartbeat and today's total.

use std::io::{self, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeZone};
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

/// A closed time range `(start, end)`.
type Range = (DateTime<Local>, DateTime<Local>);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Span {
    Day,
    Week,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayStat {
    pub date: NaiveDate,
    pub secs: u64,
}

/// Focus interval as offsets from that day's local midnight, clipped to the day.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Interval {
    pub from_secs: u32,
    pub to_secs: u32,
}

/// Index 0 is Monday. `best_start_hour` is `None` when there is no focus at all.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Patterns {
    pub weekday_avg_secs: [u64; 7],
    pub hour_secs: [[u64; 24]; 7],
    pub best_start_hour: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsView {
    pub today: NaiveDate,
    pub span: Span,
    pub start: NaiveDate,
    pub days: Vec<DayStat>,
    pub total_secs: u64,
    pub prev_total_secs: Option<u64>,
    pub average_secs: Option<u64>,
    pub goal_minutes: u32,
    pub goal_met_days: u32,
    pub sessions: Vec<Interval>,
    pub patterns: Option<Patterns>,
}

/// Days in the patterns window, and the minimum history before it is shown.
const PATTERN_DAYS: u64 = 28;
const PATTERN_MIN_HISTORY_DAYS: u64 = 7;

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
        self.spans(now, running).map(|r| overlap(r, from, to)).sum()
    }

    /// Finished sessions, plus the running one counted up to `now`.
    fn spans(
        &self,
        now: DateTime<Local>,
        running: Option<&Running>,
    ) -> impl Iterator<Item = Range> + '_ {
        let run = running.map(|r| (r.started_at, now));
        self.sessions
            .iter()
            .map(|s| (s.started_at, s.ended_at))
            .chain(run)
    }

    /// Aggregates for the Statistics window. A future `anchor` is clamped to
    /// today; a Week anchor is moved to its Monday.
    pub fn view(
        &self,
        anchor: NaiveDate,
        span: Span,
        now: DateTime<Local>,
        running: Option<&Running>,
        goal_minutes: u32,
    ) -> StatsView {
        let today = now.date_naive();
        let anchor = anchor.min(today);
        let start = match span {
            Span::Day => anchor,
            Span::Week => {
                let back = Days::new(u64::from(anchor.weekday().num_days_from_monday()));
                anchor.checked_sub_days(back).unwrap_or(anchor)
            }
        };
        let count = match span {
            Span::Day => 1,
            Span::Week => 7,
        };
        let days: Vec<DayStat> = (0..count)
            .map(|i| {
                let date = start.checked_add_days(Days::new(i)).unwrap_or(start);
                let secs = day_bounds(date, now).map_or(0, |(from, to)| {
                    self.focus_between(from, to, now, running).as_secs()
                });
                DayStat { date, secs }
            })
            .collect();
        let total_secs = days.iter().map(|d| d.secs).sum();
        let goal_secs = u64::from(goal_minutes) * 60;
        let goal_met_days = if goal_secs == 0 {
            0
        } else {
            days.iter().filter(|d| d.secs >= goal_secs).count() as u32
        };

        let is_week = span == Span::Week;
        let is_current_week = is_week && start.checked_add_days(Days::new(6)) >= Some(today);
        let average_secs = is_week.then(|| {
            let elapsed = if is_current_week {
                ((today - start).num_days() + 1) as u64
            } else {
                7
            };
            total_secs / elapsed
        });
        let prev_total_secs =
            is_week.then(|| self.prev_week_total(start, is_current_week, now, running));

        let sessions = if span == Span::Day {
            self.day_intervals(start, now, running)
        } else {
            Vec::new()
        };

        let has_history = self
            .spans(now, running)
            .map(|(s, _)| s.date_naive())
            .min()
            .zip(today.checked_sub_days(Days::new(PATTERN_MIN_HISTORY_DAYS)))
            .is_some_and(|(first, limit)| first <= limit);
        let patterns = has_history.then(|| self.patterns_window(today, now, running));

        StatsView {
            today,
            span,
            start,
            days,
            total_secs,
            prev_total_secs,
            average_secs,
            goal_minutes,
            goal_met_days,
            sessions,
            patterns,
        }
    }

    /// Total of the week before `start`. For the current week it is cut at the
    /// same weekday and time of day as `now`; otherwise it is the full week.
    fn prev_week_total(
        &self,
        start: NaiveDate,
        is_current_week: bool,
        now: DateTime<Local>,
        running: Option<&Running>,
    ) -> u64 {
        let range = || {
            let from = local_midnight(start.checked_sub_days(Days::new(7))?)?;
            let this_start = local_midnight(start)?;
            let to = if is_current_week {
                let shifted = now.naive_local().checked_sub_days(Days::new(7))?;
                let cut = Local
                    .from_local_datetime(&shifted)
                    .earliest()
                    .unwrap_or(now - chrono::Duration::days(7));
                cut.min(this_start)
            } else {
                this_start
            };
            Some((from, to))
        };
        range().map_or(0, |(from, to)| {
            self.focus_between(from, to, now, running).as_secs()
        })
    }

    /// Focus intervals of one local day, clipped to it, ordered by start.
    fn day_intervals(
        &self,
        day: NaiveDate,
        now: DateTime<Local>,
        running: Option<&Running>,
    ) -> Vec<Interval> {
        let Some((from, to)) = day_bounds(day, now) else {
            return Vec::new();
        };
        let secs = |t: DateTime<Local>| (t - from).num_seconds().max(0) as u32;
        let mut out: Vec<Interval> = self
            .spans(now, running)
            .map(|(s, e)| (s.max(from), e.min(to)))
            .filter(|(s, e)| e > s)
            .map(|(s, e)| Interval {
                from_secs: secs(s),
                to_secs: secs(e),
            })
            .collect();
        out.sort_by_key(|i| (i.from_secs, i.to_secs));
        out
    }

    /// Weekday averages and the weekday x hour matrix over the 28 local days
    /// ending today (no history gate).
    fn patterns_window(
        &self,
        today: NaiveDate,
        now: DateTime<Local>,
        running: Option<&Running>,
    ) -> Patterns {
        let mut hour_secs = [[0u64; 24]; 7];
        let first = today
            .checked_sub_days(Days::new(PATTERN_DAYS - 1))
            .unwrap_or(today);
        if let Some(window_start) = local_midnight(first) {
            for (s, e) in self.spans(now, running) {
                let (s, e) = (s.max(window_start), e.min(now));
                if e <= s {
                    continue;
                }
                let mut day = s.date_naive();
                let last = e.date_naive();
                while day <= last {
                    let wd = day.weekday().num_days_from_monday() as usize;
                    for h in 0..24u32 {
                        if let Some(bounds) = hour_bounds(day, h) {
                            hour_secs[wd][h as usize] +=
                                overlap((s, e), bounds.0, bounds.1).as_secs();
                        }
                    }
                    match day.succ_opt() {
                        Some(next) => day = next,
                        None => break,
                    }
                }
            }
        }

        // The window holds exactly four of each weekday.
        let weekday_avg_secs = hour_secs.map(|row| row.iter().sum::<u64>() / (PATTERN_DAYS / 7));
        let col = |h: usize| hour_secs.iter().map(|row| row[h]).sum::<u64>();
        let (mut best, mut best_sum) = (None, 0);
        for start in 0..=22usize {
            let sum = col(start) + col(start + 1);
            if sum > best_sum {
                (best, best_sum) = (Some(start as u32), sum);
            }
        }
        Patterns {
            weekday_avg_secs,
            hour_secs,
            best_start_hour: best,
        }
    }
}

/// Length of the overlap of `range` with `[from, to]` (zero if disjoint).
fn overlap((start, end): Range, from: DateTime<Local>, to: DateTime<Local>) -> Duration {
    let (s, e) = (start.max(from), end.min(to));
    (e - s).to_std().unwrap_or(Duration::ZERO)
}

/// `[local midnight, next local midnight)` of `day`, cut at `now`.
fn day_bounds(day: NaiveDate, now: DateTime<Local>) -> Option<Range> {
    let from = local_midnight(day)?;
    let to = day
        .succ_opt()
        .and_then(local_midnight)
        .map_or(now, |end| end.min(now));
    Some((from, to))
}

/// Bounds of local hour `h` of `day`; `None` if that hour does not exist (DST gap).
fn hour_bounds(day: NaiveDate, h: u32) -> Option<Range> {
    let at = |day: NaiveDate, h: u32| {
        day.and_hms_opt(h, 0, 0)
            .and_then(|n| Local.from_local_datetime(&n).earliest())
    };
    let start = at(day, h)?;
    let end = if h == 23 {
        day.succ_opt().and_then(|n| at(n, 0))
    } else {
        at(day, h + 1)
    };
    Some((start, end.unwrap_or(start + chrono::Duration::hours(1))))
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

    // ---- stats view ----

    fn wed() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()
    }

    /// Wednesday 2026-12-02 plus `n` days.
    fn d(n: i64) -> NaiveDate {
        wed() + CD::days(n)
    }

    fn on(day: NaiveDate, h: u32, m: u32) -> DateTime<Local> {
        Local
            .from_local_datetime(&day.and_hms_opt(h, m, 0).unwrap())
            .earliest()
            .unwrap()
    }

    fn now_wed() -> DateTime<Local> {
        on(wed(), 12, 0)
    }

    fn block(day: NaiveDate, h: u32, minutes: i64) -> Session {
        sess(on(day, h, 0), on(day, h, 0) + CD::minutes(minutes))
    }

    fn week_view(s: &Stats, anchor: NaiveDate, goal: u32) -> StatsView {
        s.view(anchor, Span::Week, now_wed(), None, goal)
    }

    #[test]
    fn stats_view_week_starts_monday() {
        assert_eq!(wed().weekday(), chrono::Weekday::Wed);
        let v = week_view(&mem(vec![]), wed(), 0);
        assert_eq!(v.start, d(-2));
        assert_eq!(v.start.weekday(), chrono::Weekday::Mon);
        assert_eq!(v.days.len(), 7);
        assert_eq!(v.days[0].date, v.start);
        assert_eq!(v.days[6].date, d(4));
    }

    #[test]
    fn stats_view_week_totals_and_average() {
        let s = mem(vec![block(d(-2), 9, 60), block(wed(), 9, 30)]);
        let v = week_view(&s, wed(), 0);
        assert_eq!(v.total_secs, 5400);
        assert_eq!(v.average_secs, Some(1800));
    }

    #[test]
    fn stats_view_past_week_average_divides_by_7() {
        let s = mem(vec![block(d(-7), 9, 70)]);
        let v = week_view(&s, d(-7), 0);
        assert_eq!(v.total_secs, 4200);
        assert_eq!(v.average_secs, Some(600));
    }

    #[test]
    fn stats_view_prev_week_like_for_like() {
        // Previous week: Mon (d(-9)) and Thu (d(-6)); now is Wed noon.
        let s = mem(vec![block(d(-9), 9, 60), block(d(-6), 9, 60)]);
        let v = week_view(&s, wed(), 0);
        assert_eq!(v.prev_total_secs, Some(3600));
        // A past week compares full vs full.
        let v = week_view(&s, d(-7), 0);
        assert_eq!(v.prev_total_secs, Some(0));
        let past = mem(vec![block(d(-16), 9, 60), block(d(-13), 9, 60)]);
        assert_eq!(week_view(&past, d(-7), 0).prev_total_secs, Some(7200));
    }

    #[test]
    fn stats_view_goal_met_days() {
        let s = mem(vec![
            block(d(-2), 9, 45),
            block(d(-1), 9, 10),
            block(wed(), 9, 30),
        ]);
        assert_eq!(week_view(&s, wed(), 30).goal_met_days, 2);
        assert_eq!(week_view(&s, wed(), 0).goal_met_days, 0);
    }

    #[test]
    fn stats_view_day_sessions_clipped() {
        let s = mem(vec![sess(on(d(-1), 23, 0), on(wed(), 1, 0))]);
        let r = running(on(wed(), 10, 0));
        let v = s.view(wed(), Span::Day, on(wed(), 10, 30), Some(&r), 0);
        assert_eq!(
            v.sessions,
            vec![
                Interval {
                    from_secs: 0,
                    to_secs: 3600
                },
                Interval {
                    from_secs: 36000,
                    to_secs: 37800
                },
            ]
        );
        assert_eq!(v.total_secs, 5400);
        assert_eq!(v.days.len(), 1);
        assert!(v.average_secs.is_none() && v.prev_total_secs.is_none());
    }

    #[test]
    fn stats_view_empty_history() {
        let v = week_view(&mem(vec![]), wed(), 30);
        assert_eq!(v.total_secs, 0);
        assert_eq!(v.average_secs, Some(0));
        assert_eq!(v.patterns, None);
    }

    #[test]
    fn stats_view_future_anchor_clamps_to_today() {
        let v = mem(vec![]).view(d(30), Span::Day, now_wed(), None, 0);
        assert_eq!(v.start, wed());
        assert_eq!(v.today, wed());
    }

    #[test]
    fn patterns_need_a_week_of_history() {
        let pat = |back: i64| week_view(&mem(vec![block(d(-back), 9, 30)]), wed(), 0).patterns;
        assert_eq!(pat(6), None);
        assert!(pat(7).is_some());
    }

    #[test]
    fn patterns_weekday_average_divides_by_4() {
        // d(-1) is a Tuesday inside the 28-day window.
        let s = mem(vec![block(d(-1), 9, 120)]);
        let p = s.patterns_window(wed(), now_wed(), None);
        assert_eq!(p.weekday_avg_secs[1], 1800);
        assert_eq!(p.weekday_avg_secs[0], 0);
    }

    #[test]
    fn hour_matrix_splits_across_midnight() {
        // d(-2) is a Monday.
        let s = mem(vec![sess(on(d(-2), 23, 30), on(d(-1), 1, 15))]);
        let p = s.patterns_window(wed(), now_wed(), None);
        assert_eq!(p.hour_secs[0][23], 1800);
        assert_eq!(p.hour_secs[1][0], 3600);
        assert_eq!(p.hour_secs[1][1], 900);
    }

    #[test]
    fn best_window_slides_and_prefers_earlier() {
        let best = |v: Vec<Session>| {
            mem(v)
                .patterns_window(wed(), now_wed(), None)
                .best_start_hour
        };
        assert_eq!(
            best(vec![block(d(-1), 10, 60), block(d(-1), 11, 60)]),
            Some(10)
        );
        assert_eq!(
            best(vec![block(d(-1), 9, 120), block(d(-3), 14, 120)]),
            Some(9)
        );
        assert_eq!(best(vec![]), None);
    }

    #[test]
    fn stats_view_dst_day_does_not_panic() {
        for (m, day) in [(3, 29), (10, 25)] {
            let date = NaiveDate::from_ymd_opt(2026, m, day).unwrap();
            let s = mem(vec![sess(on(date, 1, 0), on(date, 4, 0))]);
            let v = s.view(date, Span::Day, on(date, 12, 0), None, 0);
            assert_eq!(v.total_secs, v.days[0].secs);
            let p = s.patterns_window(date, on(date, 12, 0), None);
            assert!(p.hour_secs.iter().flatten().sum::<u64>() > 0);
        }
    }
}
