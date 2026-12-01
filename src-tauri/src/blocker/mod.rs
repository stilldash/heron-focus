//! OS-independent enforcement loop: politely closes blocked apps, then
//! suppresses (hide/minimize/retry close) any that linger. Never force-kills.

use crate::settings::BlockedApp;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long an app may linger after a polite close before it is suppressed.
pub const GRACE: Duration = Duration::from_secs(2);
/// At most one toast per app id per this window.
pub const TOAST_WINDOW: Duration = Duration::from_secs(5);

const PROTECTED: &[&str] = &[
    "com.stilldash.heronfocus",
    "com.apple.finder",
    "com.apple.dock",
    "com.apple.systemuiserver",
    "com.apple.loginwindow",
    "explorer.exe",
    "heron focus.exe",
    "heron-focus",
    "gnome-shell",
    "plasmashell",
    "systemd",
    "xorg",
    "xwayland",
    // Windows shell hosts and session/system processes.
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
    "textinputhost.exe",
    "applicationframehost.exe",
    "dwm.exe",
    "csrss.exe",
    "winlogon.exe",
    "sihost.exe",
    "ctfmon.exe",
    "runtimebroker.exe",
];

/// Heron itself, the OS shell and system processes are never touched.
pub fn is_protected(id: &str) -> bool {
    PROTECTED.iter().any(|p| p.eq_ignore_ascii_case(id))
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunningApp {
    pub pid: u32,
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Closed {
    pub id: String,
    pub name: String,
}

#[derive(Debug, PartialEq)]
pub enum CloseError {
    /// The process vanished before we could act on it.
    Gone,
    /// The process has no window to act on yet (Windows apps that live in the
    /// tray). Nothing was done: no toast, no tracking, retried on the next sweep.
    NoWindow,
    Other(String),
}

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

pub trait ProcessControl: Send {
    fn running(&self) -> Vec<RunningApp>;
    fn request_quit(&self, app: &RunningApp) -> Result<(), CloseError>;
    fn suppress(&self, app: &RunningApp) -> Result<(), CloseError>;
    /// Minimum time between two `suppress` calls for the same pid. Zero means
    /// every sweep. Linux's suppress is another SIGTERM, which must not be spammed.
    fn suppress_interval(&self) -> Duration {
        Duration::ZERO
    }
}

pub struct Enforcer<C: ProcessControl> {
    control: C,
    /// pid -> time of first sight (when the polite close was requested).
    tracked: HashMap<u32, Instant>,
    /// pid -> time of the last `suppress` call (for `suppress_interval`).
    last_suppress: HashMap<u32, Instant>,
    /// lowercase app id -> time of last toast.
    last_toast: HashMap<String, Instant>,
}

impl<C: ProcessControl> Enforcer<C> {
    pub fn new(control: C) -> Self {
        Self {
            control,
            tracked: HashMap::new(),
            last_suppress: HashMap::new(),
            last_toast: HashMap::new(),
        }
    }

    pub fn sweep(&mut self, blocked: &[BlockedApp], now: Instant) -> Vec<Closed> {
        let running = self.control.running();
        self.tracked
            .retain(|pid, _| running.iter().any(|a| a.pid == *pid));
        self.last_suppress
            .retain(|pid, _| self.tracked.contains_key(pid));

        let mut closed = Vec::new();
        for app in &running {
            if is_protected(&app.id) || !blocked.iter().any(|b| b.id.eq_ignore_ascii_case(&app.id))
            {
                continue;
            }
            match self.tracked.get(&app.pid).copied() {
                None => match self.control.request_quit(app) {
                    Ok(()) => {
                        self.tracked.insert(app.pid, now);
                        if self.toast_allowed(&app.id, now) {
                            closed.push(Closed {
                                id: app.id.clone(),
                                name: app.name.clone(),
                            });
                        }
                    }
                    // Not tracked: the close is requested again next sweep.
                    Err(CloseError::Gone | CloseError::NoWindow) => {}
                    Err(CloseError::Other(msg)) => {
                        eprintln!("heron: failed to close {}: {msg}", app.id);
                        self.tracked.insert(app.pid, now);
                    }
                },
                Some(first_seen) if now.duration_since(first_seen) >= GRACE => {
                    let interval = self.control.suppress_interval();
                    let throttled = self
                        .last_suppress
                        .get(&app.pid)
                        .is_some_and(|t| now.duration_since(*t) < interval);
                    if throttled {
                        continue;
                    }
                    self.last_suppress.insert(app.pid, now);
                    match self.control.suppress(app) {
                        Ok(()) | Err(CloseError::NoWindow) => {}
                        Err(CloseError::Gone) => {
                            self.tracked.remove(&app.pid);
                            self.last_suppress.remove(&app.pid);
                        }
                        Err(CloseError::Other(msg)) => {
                            eprintln!("heron: failed to suppress {}: {msg}", app.id);
                        }
                    }
                }
                Some(_) => {}
            }
        }
        closed
    }

    /// Called on session end.
    pub fn reset(&mut self) {
        self.tracked.clear();
        self.last_suppress.clear();
        self.last_toast.clear();
    }

    fn toast_allowed(&mut self, id: &str, now: Instant) -> bool {
        let key = id.to_ascii_lowercase();
        match self.last_toast.get(&key) {
            Some(last) if now.duration_since(*last) < TOAST_WINDOW => false,
            _ => {
                self.last_toast.insert(key, now);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct State {
        procs: Vec<RunningApp>,
        calls: Vec<String>,
        quit_result: Option<CloseError>,
        suppress_result: Option<CloseError>,
        interval: Duration,
    }

    #[derive(Clone, Default)]
    struct FakeControl(Arc<Mutex<State>>);

    impl FakeControl {
        fn set(&self, procs: &[(u32, &str)]) {
            self.0.lock().unwrap().procs = procs
                .iter()
                .map(|(pid, id)| RunningApp {
                    pid: *pid,
                    id: id.to_string(),
                    name: id.to_uppercase(),
                })
                .collect();
        }
        fn calls(&self) -> Vec<String> {
            self.0.lock().unwrap().calls.clone()
        }
    }

    impl ProcessControl for FakeControl {
        fn running(&self) -> Vec<RunningApp> {
            self.0.lock().unwrap().procs.clone()
        }
        fn request_quit(&self, app: &RunningApp) -> Result<(), CloseError> {
            let mut s = self.0.lock().unwrap();
            s.calls.push(format!("quit:{}", app.pid));
            match s.quit_result.take() {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
        fn suppress_interval(&self) -> Duration {
            self.0.lock().unwrap().interval
        }
        fn suppress(&self, app: &RunningApp) -> Result<(), CloseError> {
            let mut s = self.0.lock().unwrap();
            s.calls.push(format!("suppress:{}", app.pid));
            match s.suppress_result.take() {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }

    fn blocked(ids: &[&str]) -> Vec<BlockedApp> {
        ids.iter()
            .map(|id| BlockedApp {
                id: id.to_string(),
                name: id.to_string(),
                path: None,
            })
            .collect()
    }

    fn setup() -> (FakeControl, Enforcer<FakeControl>, Instant) {
        let fake = FakeControl::default();
        (fake.clone(), Enforcer::new(fake), Instant::now())
    }

    #[test]
    fn quits_listed_app_already_running() {
        let (fake, mut e, t0) = setup();
        fake.set(&[(1, "com.x.app")]);
        let closed = e.sweep(&blocked(&["com.x.app"]), t0);
        assert_eq!(fake.calls(), vec!["quit:1"]);
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].id, "com.x.app");
    }

    #[test]
    fn quits_app_launched_mid_session() {
        let (fake, mut e, t0) = setup();
        let b = blocked(&["com.x.app"]);
        assert!(e.sweep(&b, t0).is_empty());
        assert!(fake.calls().is_empty());
        fake.set(&[(7, "COM.X.APP")]);
        let closed = e.sweep(&b, t0 + Duration::from_secs(1));
        assert_eq!(fake.calls(), vec!["quit:7"]);
        assert_eq!(closed.len(), 1);
    }

    #[test]
    fn ignores_unlisted_apps() {
        let (fake, mut e, t0) = setup();
        fake.set(&[(1, "com.other.app")]);
        assert!(e.sweep(&blocked(&["com.x.app"]), t0).is_empty());
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn suppresses_after_grace_without_killing() {
        let (fake, mut e, t0) = setup();
        let b = blocked(&["com.x.app"]);
        fake.set(&[(1, "com.x.app")]);
        e.sweep(&b, t0);
        e.sweep(&b, t0 + Duration::from_millis(1500));
        assert_eq!(fake.calls(), vec!["quit:1"]);
        e.sweep(&b, t0 + Duration::from_millis(2100));
        e.sweep(&b, t0 + Duration::from_millis(2600));
        assert_eq!(fake.calls(), vec!["quit:1", "suppress:1", "suppress:1"]);
    }

    #[test]
    fn never_touches_protected_ids() {
        let (fake, mut e, t0) = setup();
        let ids = [
            "com.stilldash.heronfocus",
            "COM.APPLE.FINDER",
            "explorer.exe",
            "gnome-shell",
            "Heron Focus.exe",
            "ShellExperienceHost.exe",
            "StartMenuExperienceHost.exe",
            "SearchHost.exe",
            "SearchApp.exe",
            "TextInputHost.exe",
            "ApplicationFrameHost.exe",
            "DWM.exe",
            "csrss.exe",
            "winlogon.exe",
            "sihost.exe",
            "ctfmon.exe",
            "RuntimeBroker.exe",
        ];
        fake.set(
            &ids.iter()
                .enumerate()
                .map(|(i, id)| (i as u32, *id))
                .collect::<Vec<_>>(),
        );
        let b = blocked(&ids);
        assert!(e.sweep(&b, t0).is_empty());
        assert!(e.sweep(&b, t0 + Duration::from_secs(3)).is_empty());
        assert!(fake.calls().is_empty());
        assert!(is_protected("XWayland"));
        assert!(!is_protected("com.x.app"));
    }

    #[test]
    fn suppress_retry_is_throttled_by_control_interval() {
        let (fake, mut e, t0) = setup();
        fake.0.lock().unwrap().interval = GRACE;
        let b = blocked(&["com.x.app"]);
        fake.set(&[(1, "com.x.app")]);
        e.sweep(&b, t0);
        // Sweeps every 300 ms for 7 s: first suppress at 2.1 s, then once per 2 s.
        let mut t = Duration::from_millis(300);
        while t <= Duration::from_millis(7000) {
            e.sweep(&b, t0 + t);
            t += Duration::from_millis(300);
        }
        let suppresses = fake
            .calls()
            .iter()
            .filter(|c| c.starts_with("suppress"))
            .count();
        assert_eq!(suppresses, 3, "{:?}", fake.calls());
    }

    #[test]
    fn no_window_is_retried_without_toast_then_closed_once_a_window_appears() {
        let (fake, mut e, t0) = setup();
        let b = blocked(&["com.x.app"]);
        fake.set(&[(1, "com.x.app")]);
        fake.0.lock().unwrap().quit_result = Some(CloseError::NoWindow);
        assert!(e.sweep(&b, t0).is_empty());
        assert!(e.tracked.is_empty());
        // Window appears: the next sweep sends the close and toasts.
        let closed = e.sweep(&b, t0 + Duration::from_millis(300));
        assert_eq!(fake.calls(), vec!["quit:1", "quit:1"]);
        assert_eq!(closed.len(), 1);
    }

    #[test]
    fn one_toast_per_app_per_window() {
        let (fake, mut e, t0) = setup();
        let b = blocked(&["com.x.app"]);
        fake.set(&[(1, "com.x.app"), (2, "com.x.app"), (3, "com.x.app")]);
        assert_eq!(e.sweep(&b, t0).len(), 1);
        assert_eq!(fake.calls(), vec!["quit:1", "quit:2", "quit:3"]);
        fake.set(&[(4, "com.x.app")]);
        assert!(e.sweep(&b, t0 + Duration::from_secs(1)).is_empty());
        fake.set(&[(5, "com.x.app")]);
        assert_eq!(e.sweep(&b, t0 + Duration::from_secs(6)).len(), 1);
    }

    #[test]
    fn vanished_process_is_not_an_error() {
        let (fake, mut e, t0) = setup();
        let b = blocked(&["com.x.app"]);
        fake.set(&[(1, "com.x.app")]);
        fake.0.lock().unwrap().quit_result = Some(CloseError::Gone);
        assert!(e.sweep(&b, t0).is_empty());
        // Gone on suppress: forgotten, no panic, no toast.
        fake.set(&[(2, "com.x.app")]);
        e.sweep(&b, t0 + Duration::from_secs(10));
        fake.0.lock().unwrap().suppress_result = Some(CloseError::Gone);
        assert!(e.sweep(&b, t0 + Duration::from_secs(13)).is_empty());
        assert!(e.tracked.is_empty());
    }

    #[test]
    fn reset_forgets_pending() {
        let (fake, mut e, t0) = setup();
        let b = blocked(&["com.x.app"]);
        fake.set(&[(1, "com.x.app")]);
        e.sweep(&b, t0);
        e.reset();
        let closed = e.sweep(&b, t0 + Duration::from_secs(3));
        assert_eq!(fake.calls(), vec!["quit:1", "quit:1"]);
        assert_eq!(closed.len(), 1);
    }

    #[test]
    fn quit_error_is_suppressed_after_grace_with_no_toast() {
        let (fake, mut e, t0) = setup();
        let b = blocked(&["com.x.app"]);
        fake.set(&[(1, "com.x.app")]);
        fake.0.lock().unwrap().quit_result = Some(CloseError::Other("boom".into()));
        assert!(e.sweep(&b, t0).is_empty());
        assert!(e.sweep(&b, t0 + Duration::from_millis(2100)).is_empty());
        assert_eq!(fake.calls(), vec!["quit:1", "suppress:1"]);
    }

    #[test]
    fn prunes_pids_that_left() {
        let (fake, mut e, t0) = setup();
        let b = blocked(&["com.x.app"]);
        fake.set(&[(1, "com.x.app")]);
        e.sweep(&b, t0);
        fake.set(&[]);
        e.sweep(&b, t0 + Duration::from_secs(1));
        assert!(e.tracked.is_empty());
    }
}
