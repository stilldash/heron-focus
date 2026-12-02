//! Blocking sites for the length of a focus session. One elevated script per
//! session writes the hosts block, then stays alive as a watcher and removes
//! it when Heron deletes the session's marker file or Heron's process dies.
//! The script text is generated here and passed inline; it is never read
//! from disk, so a user-writable app folder can't be used to gain admin.

mod elevate;
mod script;

pub use elevate::{applescript_quote, ps_encoded, run_elevated, ElevateError};
pub use script::{ps_script, sh_script};

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tauri::AppHandle;

/// One session's guard.
#[derive(Debug, Clone)]
pub struct Guard {
    /// 8 hex chars, see `sites::new_token`.
    pub token: String,
    /// Heron's PID; the watcher cleans up when it disappears.
    pub pid: u32,
    /// `<dir>/site-guard-<token>.on`; deleting it ends the block.
    pub marker: PathBuf,
    /// `<dir>/site-guard.alive`, touched by the watcher every 2 s.
    pub alive: PathBuf,
    /// Already expanded via `sites::host_names`.
    pub hosts: Vec<String>,
    /// `sites::hosts_path()` in production, a temp file in tests.
    pub hosts_file: PathBuf,
}

#[derive(Debug, Clone)]
pub enum Job {
    Start(Guard),
    /// Remove every Heron block (left behind by a power loss).
    Cleanup {
        hosts_file: PathBuf,
    },
}

pub const ALIVE_FILE: &str = "site-guard.alive";

/// The heartbeat counts as stale (no live watcher) when older than this.
const STALE: Duration = Duration::from_secs(10);

/// Session start: create the marker, then ask for permission off the main
/// thread. The session never waits for the dialog. No sites, no prompt.
pub fn begin(app: &AppHandle, dir: &Path, sites: &[String]) {
    if sites.is_empty() {
        return;
    }
    let token = crate::sites::new_token();
    let marker = marker_path(dir, &token);
    if let Err(e) = std::fs::write(&marker, "") {
        eprintln!("heron: site guard marker: {e}");
        return;
    }
    let guard = Guard {
        token,
        pid: std::process::id(),
        marker: marker.clone(),
        alive: dir.join(ALIVE_FILE),
        hosts: crate::sites::host_names(sites),
        hosts_file: crate::sites::hosts_path(),
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let text = match run_elevated(&Job::Start(guard)) {
            Ok(()) => return,
            Err(ElevateError::Denied) => "Sites aren't blocked: permission was denied.",
            Err(ElevateError::Failed(e)) => {
                eprintln!("heron: site guard failed: {e}");
                "Sites aren't blocked"
            }
        };
        let _ = std::fs::remove_file(&marker);
        crate::toast::show(&app, text.to_string(), false);
    });
}

/// Session end, by any path: delete every marker so the watcher cleans up.
/// Pure filesystem work, safe when idle.
pub fn end(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("site-guard-") && name.ends_with(".on") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// True when no watcher has touched the heartbeat recently.
fn watcher_stale(dir: &Path) -> bool {
    std::fs::metadata(dir.join(ALIVE_FILE))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_none_or(|age| age > STALE)
}

/// Launch: a Heron block left by a power loss or a killed watcher is removed
/// with one prompt. A live watcher is left to clean up by itself.
pub fn cleanup_if_stale(dir: &Path) {
    let hosts_file = crate::sites::hosts_path();
    let has = std::fs::read_to_string(&hosts_file)
        .map(|t| crate::sites::has_block(&t))
        .unwrap_or(false);
    if !has || !watcher_stale(dir) {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = run_elevated(&Job::Cleanup { hosts_file }) {
            eprintln!("heron: site guard cleanup failed: {e:?}");
        }
    });
}

pub fn marker_path(dir: &Path, token: &str) -> PathBuf {
    dir.join(format!("site-guard-{token}.on"))
}

fn safe_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    !s.is_empty() && !s.contains(['\'', '"', '`', '$', '\n', '\r'])
}

/// Everything that goes into a script, checked before it is generated.
pub fn check_inputs(job: &Job) -> Result<(), String> {
    match job {
        Job::Cleanup { hosts_file } => {
            if !safe_path(hosts_file) {
                return Err("unsafe hosts path".into());
            }
        }
        Job::Start(g) => {
            if g.token.len() != 8 || !g.token.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("bad token".into());
            }
            if let Some(p) = [&g.marker, &g.alive, &g.hosts_file]
                .into_iter()
                .find(|p| !safe_path(p))
            {
                return Err(format!("unsafe path: {}", p.display()));
            }
            if let Some(h) = g.hosts.iter().find(|h| !crate::sites::valid_host(h)) {
                return Err(format!("bad host: {h}"));
            }
            if g.hosts.is_empty() {
                return Err("no hosts".into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Guard {
        Guard {
            token: "0a1b2c3d".into(),
            pid: 1,
            marker: "/tmp/m.on".into(),
            alive: "/tmp/a".into(),
            hosts: vec!["x.com".into()],
            hosts_file: "/tmp/hosts".into(),
        }
    }

    #[test]
    fn end_is_noop_when_idle_and_removes_markers() {
        let d = tempfile::TempDir::new().unwrap();
        end(d.path());
        let m = marker_path(d.path(), "0a1b2c3d");
        std::fs::write(&m, "").unwrap();
        std::fs::write(d.path().join("settings.json"), "{}").unwrap();
        end(d.path());
        assert!(!m.exists() && d.path().join("settings.json").exists());
    }

    #[test]
    fn missing_heartbeat_is_stale() {
        let d = tempfile::TempDir::new().unwrap();
        assert!(watcher_stale(d.path()));
        std::fs::write(d.path().join(ALIVE_FILE), "").unwrap();
        assert!(!watcher_stale(d.path()));
    }

    #[test]
    fn check_inputs_rejects_quote_in_path() {
        let mut g = guard();
        assert!(check_inputs(&Job::Start(g.clone())).is_ok());
        g.marker = "/tmp/it's.on".into();
        assert!(check_inputs(&Job::Start(g)).is_err());
    }

    #[test]
    fn check_inputs_rejects_bad_host_and_token() {
        let mut g = guard();
        g.hosts = vec!["x.com; touch /tmp/pwn".into()];
        assert!(check_inputs(&Job::Start(g)).is_err());
        let mut g = guard();
        g.token = "zzzzzzzz".into();
        assert!(check_inputs(&Job::Start(g)).is_err());
    }
}
