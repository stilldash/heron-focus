//! Shared app state and the 300 ms background loop. `step` is pure (no
//! AppHandle) and testable; `spawn_loop` performs the side effects.
//! Lock order is always session -> stats -> settings, and no lock is held
//! while emitting, toasting, touching the tray or calling the OS.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::blocker::{Closed, Enforcer, ProcessControl};
use crate::format::{minutes_label, toast_text, total_label};
use crate::session::{EndReason, Mode, Session, SessionManager, Status};
use crate::settings::Settings;
use crate::stats::{self, Stats};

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
}

/// Loop-local bookkeeping carried between steps.
#[derive(Default)]
pub struct LoopState {
    was_running: bool,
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

fn payload_for(state: &AppState, status: Status, now: DateTime<Local>) -> StatusPayload {
    let running = match &status {
        Status::Running(r) => Some(r),
        Status::Idle => None,
    };
    let today = state.stats.lock().unwrap().today_total(now, running);
    StatusPayload {
        status,
        today: total_label(today),
    }
}

/// Append to stats; failures are logged, never fatal.
fn record(stats: &mut Stats, session: &Session) {
    if let Err(e) = stats.append(session.clone()) {
        eprintln!("heron: failed to save session: {e}");
    }
}

pub fn step<C: ProcessControl>(
    state: &AppState,
    enforcer: &mut Enforcer<C>,
    ls: &mut LoopState,
    now: DateTime<Local>,
    now_instant: Instant,
) -> StepOutput {
    let (ended, status) = {
        let mut session = state.session.lock().unwrap();
        let ended = session.tick(now);
        if let Some(s) = &ended {
            record(&mut state.stats.lock().unwrap(), s);
        }
        (ended, session.status(now))
    };
    let running = match &status {
        Status::Running(r) => Some(r.clone()),
        Status::Idle => None,
    };

    if running.is_none() && ls.was_running {
        enforcer.reset();
    }
    ls.was_running = running.is_some();

    let (mut closed, mut toasts) = (Vec::new(), Vec::new());
    let mut heartbeat_due = false;
    if let Some(r) = &running {
        let blocked = state.settings.lock().unwrap().blocked.clone();
        closed = enforcer.sweep(&blocked, now_instant);
        toasts = closed.iter().map(|c| toast_text(&c.name, r)).collect();
        heartbeat_due = ls
            .last_heartbeat
            .is_none_or(|t| now_instant.duration_since(t) >= HEARTBEAT_EVERY);
        if heartbeat_due {
            ls.last_heartbeat = Some(now_instant);
        }
    } else {
        ls.last_heartbeat = None;
    }

    StepOutput {
        ended,
        closed,
        toasts,
        heartbeat_due,
        payload: payload_for(state, status, now),
    }
}

/// Validated start: stopwatch, or countdown of 25/50 minutes. Writes the
/// heartbeat immediately.
pub fn start_now(state: &AppState, mode: Mode, now: DateTime<Local>) -> Result<(), String> {
    match mode {
        Mode::Stopwatch | Mode::Countdown { minutes: 25 | 50 } => {}
        Mode::Countdown { minutes } => return Err(format!("unsupported countdown: {minutes} min")),
    }
    state
        .session
        .lock()
        .unwrap()
        .start(mode, now)
        .map_err(|e| e.to_string())?;
    if let Err(e) = stats::write_heartbeat(&state.dir, now, mode, now) {
        eprintln!("heron: failed to write heartbeat: {e}");
    }
    Ok(())
}

/// Stop, record and clear the heartbeat. `None` when idle.
pub fn stop_now(state: &AppState, now: DateTime<Local>) -> Option<Session> {
    let ended = {
        let mut session = state.session.lock().unwrap();
        let ended = session.stop(now);
        if let Some(s) = &ended {
            record(&mut state.stats.lock().unwrap(), s);
        }
        ended
    };
    if ended.is_some() {
        if let Err(e) = stats::clear_heartbeat(&state.dir) {
            eprintln!("heron: failed to clear heartbeat: {e}");
        }
    }
    ended
}

pub fn init_state(dir: PathBuf) -> std::io::Result<AppState> {
    std::fs::create_dir_all(&dir)?;
    let mut stats = Stats::load(&dir)?;
    if let Some(s) = stats::recover(&dir) {
        record(&mut stats, &s);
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
        let mut last_emitted: Option<StatusPayload> = None;
        loop {
            std::thread::sleep(TICK);
            let state = app.state::<AppState>();
            let out = step(&state, &mut enforcer, &mut ls, Local::now(), Instant::now());

            if out.heartbeat_due {
                if let Status::Running(r) = &out.payload.status {
                    if let Err(e) =
                        stats::write_heartbeat(&state.dir, r.started_at, r.mode, Local::now())
                    {
                        eprintln!("heron: failed to write heartbeat: {e}");
                    }
                }
            }
            if let Some(session) = &out.ended {
                let _ = stats::clear_heartbeat(&state.dir);
                let _ = app.emit("session-ended", session);
                crate::tray::set_running(&app, false);
                if session.end_reason == EndReason::Completed {
                    let len = (session.ended_at - session.started_at)
                        .to_std()
                        .unwrap_or_default();
                    crate::toast::show(
                        &app,
                        format!("Focus complete · {}", minutes_label(len)),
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
            if panel_visible || last_emitted.as_ref() != Some(&out.payload) {
                let _ = app.emit("status", &out.payload);
                last_emitted = Some(out.payload);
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
        assert!(start_now(&state, Mode::Countdown { minutes: 30 }, t0()).is_err());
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
    fn init_recovers_interrupted_session() {
        let tmp = TempDir::new().unwrap();
        stats::write_heartbeat(tmp.path(), t0(), Mode::Stopwatch, t0() + CD::minutes(4)).unwrap();
        let state = init_state(tmp.path().to_path_buf()).unwrap();
        let stats = state.stats.lock().unwrap();
        assert_eq!(stats.sessions().len(), 1);
        assert_eq!(stats.sessions()[0].end_reason, EndReason::Interrupted);
    }
}
