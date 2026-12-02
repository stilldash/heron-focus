//! Blocking sites for the length of a focus session. One elevated script per
//! session writes the hosts block, then stays alive as a watcher and removes
//! it when Heron deletes the session's marker file or Heron's process dies.
//! The script text is generated here and passed inline; it is never read
//! from disk, so a user-writable app folder can't be used to gain admin.
//! The elevated side only reads the marker, never writes into the app
//! folder, so links planted there can't redirect a privileged write.

mod elevate;
mod script;

pub use elevate::{applescript_quote, ps_encoded, run_elevated, ElevateError};
pub use script::{ps_script, sh_script};

use std::path::{Path, PathBuf};
use std::time::Duration;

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
    /// Already expanded via `sites::host_names`.
    pub hosts: Vec<String>,
    /// `sites::hosts_path()` in production, a temp file in tests.
    pub hosts_file: PathBuf,
}

#[derive(Debug, Clone)]
pub enum Job {
    Start(Guard),
    /// Remove these sessions' blocks (left behind by a power loss).
    /// Named tokens only, so a session started meanwhile keeps its block.
    Cleanup {
        hosts_file: PathBuf,
        tokens: Vec<String>,
    },
}

/// A dead Heron's watcher notices within 2 s and removes its own block.
const WATCHER_GRACE: Duration = Duration::from_secs(5);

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
        // No toast if the session already ended while the dialog was open.
        if std::fs::remove_file(&marker).is_ok() {
            crate::toast::show(&app, text.to_string(), false);
        }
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

fn hosts_tokens(hosts_file: &Path) -> Vec<String> {
    std::fs::read_to_string(hosts_file)
        .map(|t| crate::sites::block_tokens(&t))
        .unwrap_or_default()
}

/// Launch: markers left by a crash are deleted so old watchers stop. A
/// block still there after they had time to clean up was left by a power
/// loss or a killed watcher, and is removed with one prompt.
pub fn cleanup_leftovers(dir: &Path) {
    end(dir);
    let hosts_file = crate::sites::hosts_path();
    if hosts_tokens(&hosts_file).is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(WATCHER_GRACE);
        let tokens = hosts_tokens(&hosts_file);
        if tokens.is_empty() {
            return;
        }
        if let Err(e) = run_elevated(&Job::Cleanup { hosts_file, tokens }) {
            eprintln!("heron: site guard cleanup failed: {e:?}");
        }
    });
}

pub fn marker_path(dir: &Path, token: &str) -> PathBuf {
    dir.join(format!("site-guard-{token}.on"))
}

fn valid_token(t: &str) -> bool {
    t.len() == 8
        && t.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn safe_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    !s.is_empty() && !s.contains(['\'', '"', '`', '$', '\n', '\r'])
}

/// Everything that goes into a script, checked before it is generated.
pub fn check_inputs(job: &Job) -> Result<(), String> {
    match job {
        Job::Cleanup { hosts_file, tokens } => {
            if !safe_path(hosts_file) {
                return Err("unsafe hosts path".into());
            }
            if tokens.is_empty() || !tokens.iter().all(|t| valid_token(t)) {
                return Err("bad tokens".into());
            }
        }
        Job::Start(g) => {
            if !valid_token(&g.token) {
                return Err("bad token".into());
            }
            if let Some(p) = [&g.marker, &g.hosts_file]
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
    fn check_inputs_cleanup_needs_valid_tokens() {
        let job = |tokens: Vec<&str>| Job::Cleanup {
            hosts_file: "/tmp/hosts".into(),
            tokens: tokens.into_iter().map(String::from).collect(),
        };
        assert!(check_inputs(&job(vec!["0a1b2c3d"])).is_ok());
        assert!(check_inputs(&job(vec![])).is_err());
        assert!(check_inputs(&job(vec!["0A1B2C3D"])).is_err());
        assert!(check_inputs(&job(vec!["x';rm"])).is_err());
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
