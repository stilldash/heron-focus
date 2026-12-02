//! Shared app state and the 300 ms background loop. `step` is pure (no
//! AppHandle) and testable; `spawn_loop` performs the side effects.
//! Lock order is always session -> stats -> settings, and no lock is held
//! while emitting, toasting, touching the tray or calling the OS.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDate};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::blocker::{Closed, Enforcer, ProcessControl};
use crate::format::{day_label, minutes_label, toast_text, total_label};
use crate::session::{EndReason, Mode, Session, SessionManager, Status};
use crate::settings::{Settings, PRESET_RANGE};
use crate::stats::{self, Span, Stats, StatsView};

#[cfg(target_os = "linux")]
pub type PlatformControl = crate::blocker::linux::LinuxControl;
#[cfg(target_os = "macos")]
pub type PlatformControl = crate::blocker::macos::MacControl;
#[cfg(target_os = "windows")]
pub type PlatformControl = crate::blocker::windows::WinControl;

#[cfg(target_os = "linux")]
fn platform_control() -> PlatformControl {
    crate::blocker::linux::LinuxControl
}
#[cfg(target_os = "macos")]
fn platform_control() -> PlatformControl {
    crate::blocker::macos::MacControl
}
#[cfg(target_os = "windows")]
fn platform_control() -> PlatformControl {
    crate::blocker::windows::WinControl
}

const TICK: Duration = Duration::from_millis(300);
const HEARTBEAT_EVERY: Duration = Duration::from_secs(30);

pub struct AppState {
    pub session: Mutex<SessionManager>,
    pub stats: Mutex<Stats>,
    pub settings: Mutex<Settings>,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusPayload {
    pub status: Status,
    pub today: String,
    pub today_secs: u64,
    /// Daily goal in minutes, 0 = off.
    pub goal_minutes: u32,
    pub presets: [u32; 2],
    /// Last 7 local days, oldest first, today last.
    pub week: Vec<DayTotal>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayTotal {
    /// Local calendar day, serialized as "YYYY-MM-DD".
    pub date: NaiveDate,
    /// One-letter weekday, e.g. "M".
    pub initial: String,
    /// Accessible label (aria-label), e.g. "Mon 30 Nov · 1 h 20 min".
    pub label: String,
    pub secs: u64,
}

/// Loop-local bookkeeping carried between steps.
#[derive(Default)]
pub struct LoopState {
    /// `started_at` of the session seen on the previous step.
    running_since: Option<DateTime<Local>>,
    last_heartbeat: Option<Instant>,
}

pub struct StepOutput {
    pub ended: Option<Session>,
    pub closed: Vec<Closed>,
    /// Ready-to-show toast copy, parallel to `closed`.
    pub toasts: Vec<String>,
    pub heartbeat_due: bool,
    pub payload: StatusPayload,
}

pub fn payload_now(state: &AppState, now: DateTime<Local>) -> StatusPayload {
    let status = state.session.lock().unwrap().status(now);
    payload_for(state, status, now)
}

/// Statistics for the Statistics window; locks are taken one at a time.
pub fn stats_now(
    state: &AppState,
    anchor: NaiveDate,
    span: Span,
    now: DateTime<Local>,
) -> StatsView {
    let status = state.session.lock().unwrap().status(now);
    let running = match &status {
        Status::Running(r) => Some(r),
        Status::Idle => None,
    };
    let goal_minutes = state.settings.lock().unwrap().daily_goal_minutes;
    state
        .stats
        .lock()
        .unwrap()
        .view(anchor, span, now, running, goal_minutes)
}

fn payload_for(state: &AppState, status: Status, now: DateTime<Local>) -> StatusPayload {
    let running = match &status {
        Status::Running(r) => Some(r),
        Status::Idle => None,
    };
    let totals = state.stats.lock().unwrap().week_totals(now, running);
    let (presets, goal_minutes) = {
        let settings = state.settings.lock().unwrap();
        (settings.presets, settings.daily_goal_minutes)
    };
    let today = totals[6];
    StatusPayload {
        status,
        today: total_label(today),
        today_secs: today.as_secs(),
        goal_minutes,
        presets,
        week: week_days(&totals, now),
    }
}

fn week_days(totals: &[Duration; 7], now: DateTime<Local>) -> Vec<DayTotal> {
    totals
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let day = now.date_naive() - chrono::Days::new(6 - i as u64);
            let name = if i == 6 {
                "Today".to_string()
            } else {
                day.format("%a %-d %b").to_string()
            };
            DayTotal {
                date: day,
                initial: day.format("%a").to_string().chars().take(1).collect(),
                label: format!("{name} · {}", day_label(*d)),
                secs: d.as_secs(),
            }
        })
        .collect()
}

fn clear_hb(dir: &std::path::Path) {
    if let Err(e) = stats::clear_heartbeat(dir) {
        eprintln!("heron: failed to clear heartbeat: {e}");
    }
}

/// Coarse change key: at most one change per second while running.
pub fn status_key(p: &StatusPayload) -> (Option<(DateTime<Local>, u64)>, String) {
    let run = match &p.status {
        Status::Running(r) => Some((r.started_at, r.elapsed.as_secs())),
        Status::Idle => None,
    };
    (run, p.today.clone())
}

/// Append to stats; failures are logged, never fatal. Returns whether the
/// session was saved: callers clear the heartbeat only then, so a failed save
/// can still be recovered from it on the next launch.
fn record(stats: &mut Stats, session: &Session) -> bool {
    match stats.append(session.clone()) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("heron: failed to save session: {e}");
            false
        }
    }
}

pub fn step<C: ProcessControl>(
    state: &AppState,
    enforcer: &mut Enforcer<C>,
    ls: &mut LoopState,
    now: DateTime<Local>,
    now_instant: Instant,
) -> StepOutput {
    let mut heartbeat_due = false;
    let (ended, status) = {
        let mut session = state.session.lock().unwrap();
        let ended = session.tick(now);
        if let Some(s) = &ended {
            // Under the session lock so a fresh start's heartbeat survives.
            if record(&mut state.stats.lock().unwrap(), s) {
                clear_hb(&state.dir);
            }
            crate::site_guard::end(&state.dir);
            crate::dnd::end(&state.dir);
        }
        let status = session.status(now);
        if let Status::Running(r) = &status {
            heartbeat_due = ls
                .last_heartbeat
                .is_none_or(|t| now_instant.duration_since(t) >= HEARTBEAT_EVERY);
            if heartbeat_due {
                ls.last_heartbeat = Some(now_instant);
                // Written under the lock so stop_session cannot interleave.
                if let Err(e) = stats::write_heartbeat(&state.dir, r.started_at, r.mode, now) {
                    eprintln!("heron: failed to write heartbeat: {e}");
                }
            }
        } else {
            ls.last_heartbeat = None;
        }
        (ended, status)
    };
    let running = match &status {
        Status::Running(r) => Some(r.clone()),
        Status::Idle => None,
    };

    // New session (idle in between, or stop->start within one tick) => reset.
    let since = running.as_ref().map(|r| r.started_at);
    if ls.running_since.is_some() && ls.running_since != since {
        enforcer.reset();
    }
    ls.running_since = since;

    let (mut closed, mut toasts) = (Vec::new(), Vec::new());
    if let Some(r) = &running {
        let blocked = state.settings.lock().unwrap().blocked.clone();
        closed = enforcer.sweep(&blocked, now_instant);
        toasts = closed.iter().map(|c| toast_text(&c.name, r)).collect();
    }

    StepOutput {
        ended,
        closed,
        toasts,
        heartbeat_due,
        payload: payload_for(state, status, now),
    }
}

/// Stopwatch, or a countdown within the preset range (the presets are
/// user-editable, and the debug-build 1-minute pill is inside it too).
fn validate_mode(mode: Mode) -> Result<(), String> {
    match mode {
        Mode::Stopwatch => Ok(()),
        Mode::Countdown { minutes } if PRESET_RANGE.contains(&minutes) => Ok(()),
        Mode::Countdown { minutes } => Err(format!("unsupported countdown: {minutes} min")),
    }
}

/// Validated start: stopwatch, or a countdown of 1 to 180 minutes. Writes the
/// heartbeat immediately.
pub fn start_now(state: &AppState, mode: Mode, now: DateTime<Local>) -> Result<(), String> {
    validate_mode(mode)?;
    let mut session = state.session.lock().unwrap();
    session.start(mode, now).map_err(|e| e.to_string())?;
    if let Err(e) = stats::write_heartbeat(&state.dir, now, mode, now) {
        eprintln!("heron: failed to write heartbeat: {e}");
    }
    Ok(())
}

/// Stop, record and clear the heartbeat. `None` when idle. If a long gap
/// (sleep) means the session already ended, that ending is recorded instead.
pub fn stop_now(state: &AppState, now: DateTime<Local>) -> Option<Session> {
    let mut session = state.session.lock().unwrap();
    let ended = session.tick(now).or_else(|| session.stop(now));
    if let Some(s) = &ended {
        if record(&mut state.stats.lock().unwrap(), s) {
            clear_hb(&state.dir);
        }
        crate::site_guard::end(&state.dir);
        crate::dnd::end(&state.dir);
    }
    ended
}

pub fn init_state(dir: PathBuf) -> std::io::Result<AppState> {
    std::fs::create_dir_all(&dir)?;
    let mut stats = Stats::load(&dir)?;
    if let Some(s) = stats::recover(&dir) {
        if record(&mut stats, &s) {
            clear_hb(&dir);
        }
    }
    Ok(AppState {
        session: Mutex::new(SessionManager::new()),
        stats: Mutex::new(stats),
        settings: Mutex::new(Settings::load(&dir)),
        dir,
    })
}

pub fn spawn_loop(app: AppHandle) {
    std::thread::spawn(move || {
        let mut enforcer = Enforcer::new(platform_control());
        let mut ls = LoopState::default();
        let mut last_key = None;
        loop {
            std::thread::sleep(TICK);
            let state = app.state::<AppState>();
            let out = step(&state, &mut enforcer, &mut ls, Local::now(), Instant::now());

            if let Some(session) = &out.ended {
                let _ = app.emit("session-ended", session);
                crate::tray::set_running(&app, false);
                if session.end_reason == EndReason::Completed {
                    let len = (session.ended_at - session.started_at)
                        .to_std()
                        .unwrap_or_default();
                    crate::toast::show(
                        &app,
                        format!("Session complete · {}", minutes_label(len)),
                        true,
                    );
                }
            }
            for text in out.toasts {
                crate::toast::show(&app, text, false);
            }

            let panel_visible = app
                .get_webview_window("panel")
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            let key = status_key(&out.payload);
            if panel_visible || last_key.as_ref() != Some(&key) {
                let _ = app.emit("status", &out.payload);
                last_key = Some(key);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocker::{CloseError, RunningApp};
    use crate::settings::BlockedApp;
    use chrono::{Duration as CD, TimeZone};
    use std::sync::Arc;
    use tempfile::TempDir;

    #[derive(Clone, Default)]
    struct FakeControl(Arc<Mutex<(Vec<RunningApp>, Vec<String>)>>);

    impl FakeControl {
        fn set(&self, procs: &[(u32, &str)]) {
            self.0.lock().unwrap().0 = procs
                .iter()
                .map(|(pid, id)| RunningApp {
                    pid: *pid,
                    id: id.to_string(),
                    name: id.to_uppercase(),
                })
                .collect();
        }
        fn calls(&self) -> Vec<String> {
            self.0.lock().unwrap().1.clone()
        }
    }

    impl ProcessControl for FakeControl {
        fn running(&self) -> Vec<RunningApp> {
            self.0.lock().unwrap().0.clone()
        }
        fn request_quit(&self, app: &RunningApp) -> Result<(), CloseError> {
            self.0.lock().unwrap().1.push(format!("quit:{}", app.pid));
            Ok(())
        }
        fn suppress(&self, app: &RunningApp) -> Result<(), CloseError> {
            self.0
                .lock()
                .unwrap()
                .1
                .push(format!("suppress:{}", app.pid));
            Ok(())
        }
    }

    fn t0() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap()
    }

    fn fixture() -> (
        TempDir,
        AppState,
        FakeControl,
        Enforcer<FakeControl>,
        LoopState,
    ) {
        let tmp = TempDir::new().unwrap();
        let state = init_state(tmp.path().to_path_buf()).unwrap();
        state.settings.lock().unwrap().blocked = vec![BlockedApp {
            id: "com.x.app".into(),
            name: "X".into(),
            path: None,
        }];
        let fake = FakeControl::default();
        let enforcer = Enforcer::new(fake.clone());
        (tmp, state, fake, enforcer, LoopState::default())
    }

    #[test]
    fn step_appends_completed_countdown() {
        let (_tmp, state, _fake, mut e, mut ls) = fixture();
        let i0 = Instant::now();
        start_now(&state, Mode::Countdown { minutes: 25 }, t0()).unwrap();
        for min in 1..=24 {
            let out = step(&state, &mut e, &mut ls, t0() + CD::minutes(min), i0);
            assert!(out.ended.is_none());
        }
        let out = step(
            &state,
            &mut e,
            &mut ls,
            t0() + CD::minutes(25) + CD::seconds(1),
            i0 + Duration::from_millis(300),
        );
        let ended = out.ended.expect("session ended");
        assert_eq!(ended.end_reason, EndReason::Completed);
        assert_eq!(ended.ended_at, t0() + CD::minutes(25));
        assert_eq!(state.stats.lock().unwrap().sessions().len(), 1);
        assert_eq!(out.payload.status, Status::Idle);
        assert!(!state.session.lock().unwrap().is_running());
    }

    fn guard_marker(state: &AppState) -> std::path::PathBuf {
        let m = crate::site_guard::marker_path(&state.dir, "0a1b2c3d");
        std::fs::write(&m, "").unwrap();
        m
    }

    #[test]
    fn countdown_end_removes_guard_markers() {
        let (_tmp, state, _fake, mut e, mut ls) = fixture();
        let i0 = Instant::now();
        start_now(&state, Mode::Countdown { minutes: 1 }, t0()).unwrap();
        let m = guard_marker(&state);
        step(&state, &mut e, &mut ls, t0() + CD::seconds(30), i0);
        assert!(m.exists(), "kept while running");
        step(&state, &mut e, &mut ls, t0() + CD::seconds(61), i0);
        assert!(!m.exists());
    }

    #[test]
    fn stop_now_removes_guard_markers() {
        let (_tmp, state, _fake, _e, _ls) = fixture();
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        let m = guard_marker(&state);
        stop_now(&state, t0() + CD::minutes(5));
        assert!(!m.exists());
    }

    #[test]
    fn step_sweeps_only_while_running() {
        let (_tmp, state, fake, mut e, mut ls) = fixture();
        let i0 = Instant::now();
        fake.set(&[(1, "com.x.app")]);
        let out = step(&state, &mut e, &mut ls, t0(), i0);
        assert!(out.closed.is_empty());
        assert!(fake.calls().is_empty(), "no sweep while idle");

        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        let out = step(
            &state,
            &mut e,
            &mut ls,
            t0(),
            i0 + Duration::from_millis(300),
        );
        assert_eq!(fake.calls(), vec!["quit:1"]);
        assert_eq!(out.closed.len(), 1);
        assert_eq!(out.toasts.len(), 1);
        assert!(out.toasts[0].starts_with("COM.X.APP closed"));
    }

    #[test]
    fn heartbeat_due_immediately_then_every_30s() {
        let (_tmp, state, _fake, mut e, mut ls) = fixture();
        let i0 = Instant::now();
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        assert!(step(&state, &mut e, &mut ls, t0(), i0).heartbeat_due);
        let s = |ms| i0 + Duration::from_millis(ms);
        assert!(!step(&state, &mut e, &mut ls, t0(), s(300)).heartbeat_due);
        assert!(!step(&state, &mut e, &mut ls, t0(), s(29_000)).heartbeat_due);
        assert!(step(&state, &mut e, &mut ls, t0(), s(30_000)).heartbeat_due);
    }

    #[test]
    fn running_to_idle_resets_enforcer() {
        let (_tmp, state, fake, mut e, mut ls) = fixture();
        let i0 = Instant::now();
        fake.set(&[(1, "com.x.app")]);
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        step(&state, &mut e, &mut ls, t0(), i0);
        stop_now(&state, t0() + CD::seconds(1)).unwrap();
        step(
            &state,
            &mut e,
            &mut ls,
            t0() + CD::seconds(1),
            i0 + Duration::from_secs(1),
        );
        // New session: pid 1 is treated as first sight again (quit, not suppress).
        start_now(&state, Mode::Stopwatch, t0() + CD::seconds(3)).unwrap();
        step(
            &state,
            &mut e,
            &mut ls,
            t0() + CD::seconds(3),
            i0 + Duration::from_secs(3),
        );
        assert_eq!(fake.calls(), vec!["quit:1", "quit:1"]);
    }

    #[test]
    fn start_validates_mode_and_heartbeat() {
        let (tmp, state, ..) = fixture();
        assert!(start_now(&state, Mode::Countdown { minutes: 181 }, t0()).is_err());
        assert!(!tmp.path().join("heartbeat.json").exists());
        start_now(&state, Mode::Countdown { minutes: 50 }, t0()).unwrap();
        assert!(tmp.path().join("heartbeat.json").exists());
        assert!(start_now(&state, Mode::Stopwatch, t0()).is_err());
    }

    #[test]
    fn stop_now_records_and_clears_heartbeat() {
        let (tmp, state, ..) = fixture();
        assert!(stop_now(&state, t0()).is_none());
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        let s = stop_now(&state, t0() + CD::minutes(5)).unwrap();
        assert_eq!(s.end_reason, EndReason::Stopped);
        assert_eq!(state.stats.lock().unwrap().sessions().len(), 1);
        assert!(!tmp.path().join("heartbeat.json").exists());
    }

    #[test]
    fn failed_save_keeps_the_heartbeat() {
        let (tmp, state, ..) = fixture();
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        // A directory where sessions.json should go makes the atomic rename fail.
        std::fs::create_dir(tmp.path().join("sessions.json")).unwrap();
        let s = stop_now(&state, t0() + CD::minutes(5)).unwrap();
        assert_eq!(s.end_reason, EndReason::Stopped);
        assert!(state.stats.lock().unwrap().sessions().is_empty());
        assert!(tmp.path().join("heartbeat.json").exists());
    }

    #[test]
    fn init_recovers_interrupted_session() {
        let tmp = TempDir::new().unwrap();
        stats::write_heartbeat(tmp.path(), t0(), Mode::Stopwatch, t0() + CD::minutes(4)).unwrap();
        let state = init_state(tmp.path().to_path_buf()).unwrap();
        let stats = state.stats.lock().unwrap();
        assert_eq!(stats.sessions().len(), 1);
        assert_eq!(stats.sessions()[0].end_reason, EndReason::Interrupted);
        assert!(!tmp.path().join("heartbeat.json").exists());
    }

    #[test]
    fn no_heartbeat_left_after_stop_even_if_step_was_due() {
        let (tmp, state, _fake, mut e, mut ls) = fixture();
        let i0 = Instant::now();
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        let out = step(&state, &mut e, &mut ls, t0(), i0);
        assert!(out.heartbeat_due);
        stop_now(&state, t0() + CD::seconds(1)).unwrap();
        assert!(!tmp.path().join("heartbeat.json").exists());
        step(
            &state,
            &mut e,
            &mut ls,
            t0() + CD::seconds(2),
            i0 + Duration::from_secs(40),
        );
        assert!(!tmp.path().join("heartbeat.json").exists());
    }

    #[test]
    fn natural_end_keeps_fresh_start_heartbeat() {
        let (tmp, state, _fake, mut e, mut ls) = fixture();
        let i0 = Instant::now();
        start_now(&state, Mode::Countdown { minutes: 25 }, t0()).unwrap();
        step(
            &state,
            &mut e,
            &mut ls,
            t0() + CD::minutes(25) + CD::seconds(1),
            i0,
        );
        assert!(!tmp.path().join("heartbeat.json").exists());
        start_now(&state, Mode::Stopwatch, t0() + CD::minutes(26)).unwrap();
        step(
            &state,
            &mut e,
            &mut ls,
            t0() + CD::minutes(26),
            i0 + Duration::from_millis(300),
        );
        assert!(tmp.path().join("heartbeat.json").exists());
    }

    #[test]
    fn status_key_changes_once_per_second() {
        let (_tmp, state, ..) = fixture();
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        let k = |ms| status_key(&payload_now(&state, t0() + CD::milliseconds(ms)));
        assert_eq!(k(1000), k(1600));
        assert_ne!(k(1600), k(2100));
    }

    #[test]
    fn stop_then_start_within_one_tick_resets_enforcer() {
        let (_tmp, state, fake, mut e, mut ls) = fixture();
        let i0 = Instant::now();
        fake.set(&[(1, "com.x.app")]);
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        step(&state, &mut e, &mut ls, t0(), i0);
        stop_now(&state, t0() + CD::seconds(1)).unwrap();
        start_now(&state, Mode::Stopwatch, t0() + CD::seconds(1)).unwrap();
        step(
            &state,
            &mut e,
            &mut ls,
            t0() + CD::seconds(1),
            i0 + Duration::from_millis(300),
        );
        assert_eq!(fake.calls(), vec!["quit:1", "quit:1"]);
    }

    #[test]
    fn stop_after_long_gap_records_interrupted_not_the_sleep() {
        let (_tmp, state, ..) = fixture();
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        let s = stop_now(&state, t0() + CD::hours(8)).unwrap();
        assert_eq!(s.end_reason, EndReason::Interrupted);
        assert_eq!(s.ended_at, t0());
    }

    #[test]
    fn countdown_must_be_within_preset_range() {
        let cd = |minutes| validate_mode(Mode::Countdown { minutes });
        assert!(cd(1).is_ok() && cd(25).is_ok() && cd(37).is_ok() && cd(180).is_ok());
        assert!(cd(0).is_err() && cd(181).is_err());
        assert!(validate_mode(Mode::Stopwatch).is_ok());
    }

    #[test]
    fn payload_carries_week_goal_and_presets() {
        let (_tmp, state, ..) = fixture();
        {
            let mut s = state.settings.lock().unwrap();
            s.presets = [15, 40];
            s.daily_goal_minutes = 120;
        }
        start_now(&state, Mode::Stopwatch, t0()).unwrap();
        let p = payload_now(&state, t0() + CD::minutes(30));
        assert_eq!(p.presets, [15, 40]);
        assert_eq!(p.goal_minutes, 120);
        assert_eq!(p.today_secs, 30 * 60);
        assert_eq!(p.week.len(), 7);
        assert_eq!(p.week[6].secs, 30 * 60);
        assert_eq!(p.week[6].label, "Today · 30 min");
        // 2026-12-01 is a Tuesday; the day before is Monday.
        assert_eq!(p.week[6].initial, "T");
        assert_eq!(p.week[5].initial, "M");
        assert_eq!(p.week[5].label, "Mon 30 Nov · 0 min");
    }

    #[test]
    fn week_days_carry_dates() {
        let (_tmp, state, ..) = fixture();
        let now = t0() + CD::minutes(30);
        let p = payload_now(&state, now);
        assert_eq!(p.week.last().unwrap().date, now.date_naive());
        assert_eq!(p.week[0].date, now.date_naive() - chrono::Days::new(6));
    }
}
