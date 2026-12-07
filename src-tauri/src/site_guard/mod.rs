//! Blocking sites for the length of a focus session.
//!
//! Preferred: the site helper (`helper`), installed once with one system
//! dialog. A session then only writes a request file into the helper's spool
//! and deletes it at the end; no dialog per session.
//!
//! Fallback while the helper isn't installed: one elevated script per
//! session writes the hosts block, then stays alive as a watcher and removes
//! it when Heron deletes the session's marker file or Heron's process dies.
//! The script text is generated here and passed inline; it is never read
//! from disk, so a user-writable app folder can't be used to gain admin.
//! The elevated side only reads the marker, never writes into the app
//! folder, so links planted there can't redirect a privileged write.

mod elevate;
pub mod helper;
pub mod helper_script;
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
    /// Install (or update) the site helper. Idempotent.
    InstallHelper,
    /// Remove the site helper and every Heron block.
    UninstallHelper,
}

/// A dead Heron's watcher notices within 2 s and removes its own block.
const WATCHER_GRACE: Duration = Duration::from_secs(5);

/// Session start: create the marker, then ask for permission off the main
/// thread. The session never waits for the dialog. No sites, no prompt.
/// With the helper installed, this is only a request file: no dialog.
pub fn begin(app: &AppHandle, dir: &Path, sites: &[String]) {
    if sites.is_empty() {
        return;
    }
    let token = crate::sites::new_token();
    let marker = marker_path(dir, &token);
    let hosts = crate::sites::host_names(sites);
    // The marker keeps this session's hosts, for a handover to the helper
    // installed mid-session (`install_helper`).
    if let Err(e) = std::fs::write(&marker, hosts.join("\n")) {
        eprintln!("heron: site guard marker: {e}");
        return;
    }
    let pid = std::process::id();
    let installed = helper::installed_version(&helper::version_file());
    if helper::route(installed) == helper::Route::Helper {
        // Never the watcher next to a helper: the helper would strip its block.
        if let Err(e) = helper::write_request(&helper::spool_dir(), &token, pid, &hosts) {
            eprintln!("heron: site helper request: {e}");
            let _ = std::fs::remove_file(&marker);
            crate::toast::show(app, "Sites aren't blocked".to_string(), false);
        }
        return;
    }
    let guard = Guard {
        token,
        pid,
        marker: marker.clone(),
        hosts,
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

/// Session end, by any path: delete every marker so the watcher cleans up,
/// and the helper request of the same token so the helper does.
/// Pure filesystem work, safe when idle.
pub fn end(dir: &Path) {
    end_in(dir, &helper::spool_dir());
}

fn end_in(dir: &Path, spool: &Path) {
    for token in marker_tokens(dir) {
        // A request that couldn't be deleted keeps its marker, so the next
        // end (or launch) tries again.
        if helper::remove_request(spool, &token) {
            let _ = std::fs::remove_file(marker_path(dir, &token));
        }
    }
}

/// Tokens of the session markers in Heron's data dir.
fn marker_tokens(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let t = name.strip_prefix("site-guard-")?.strip_suffix(".on")?;
            valid_token(t).then(|| t.to_string())
        })
        .collect()
}

/// Install the helper with one system dialog. `Ok(false)`: the user said
/// no. Blocking; call it off the main thread. A session running on the
/// per-session watcher is handed over to the helper, so its block stays.
pub fn install_helper(dir: &Path) -> Result<bool, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ASKING: AtomicBool = AtomicBool::new(false);
    if ASKING.swap(true, Ordering::SeqCst) {
        return Err("The permission dialog is already open.".into());
    }
    let res = run_elevated(&Job::InstallHelper);
    ASKING.store(false, Ordering::SeqCst);
    match res {
        Ok(()) => {}
        Err(ElevateError::Denied) => return Ok(false),
        Err(ElevateError::Failed(e)) => return Err(e),
    }
    if !helper::installed() {
        return Err("the site helper didn't install".into());
    }
    handover(dir, &helper::spool_dir());
    Ok(true)
}

/// A session running on the watcher gets a helper request with its own
/// hosts (kept in its marker), so the helper keeps its block.
fn handover(dir: &Path, spool: &Path) {
    for token in marker_tokens(dir) {
        let Ok(text) = std::fs::read_to_string(marker_path(dir, &token)) else {
            continue;
        };
        let hosts: Vec<String> = text
            .lines()
            .filter(|h| crate::sites::valid_host(h))
            .map(str::to_string)
            .collect();
        if !hosts.is_empty() {
            let _ = helper::write_request(spool, &token, std::process::id(), &hosts);
        }
    }
}

/// Installer entry points (`heron-focus --install-helper` from the Windows
/// installer, `--uninstall-helper` from its uninstaller; they work on every
/// system). `None`: not a helper command, start the app.
pub fn cli(args: &[String]) -> Option<i32> {
    let job = match args.get(1).map(String::as_str) {
        Some("--install-helper") if helper::installed() => return Some(0),
        Some("--install-helper") => Job::InstallHelper,
        Some("--uninstall-helper") if !helper::version_file().exists() => return Some(0),
        Some("--uninstall-helper") => Job::UninstallHelper,
        _ => return None,
    };
    Some(match run_elevated(&job) {
        Ok(()) => 0,
        Err(ElevateError::Denied) => 1,
        Err(ElevateError::Failed(e)) => {
            eprintln!("heron: site helper: {e}");
            2
        }
    })
}

fn hosts_tokens(hosts_file: &Path) -> Vec<String> {
    std::fs::read_to_string(hosts_file)
        .map(|t| crate::sites::block_tokens(&t))
        .unwrap_or_default()
}

/// Launch: markers (and helper requests) left by a crash are deleted so old
/// watchers stop. With the helper installed that's all: it removes blocks
/// without a live request itself. Otherwise a block still there after the
/// watchers had time to clean up was left by a power loss or a killed
/// watcher, and is removed with one prompt.
pub fn cleanup_leftovers(dir: &Path) {
    end(dir);
    if helper::route(helper::installed_version(&helper::version_file())) == helper::Route::Helper {
        return;
    }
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
        Job::InstallHelper | Job::UninstallHelper => {}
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
        let spool = d.path().join("spool");
        end_in(d.path(), &spool);
        let m = marker_path(d.path(), "0a1b2c3d");
        std::fs::write(&m, "").unwrap();
        std::fs::write(d.path().join("settings.json"), "{}").unwrap();
        end_in(d.path(), &spool);
        assert!(!m.exists() && d.path().join("settings.json").exists());
    }

    #[test]
    fn end_removes_matching_helper_requests() {
        let d = tempfile::TempDir::new().unwrap();
        let spool = d.path().join("spool");
        std::fs::create_dir(&spool).unwrap();
        let hosts = vec!["x.com".to_string()];
        helper::write_request(&spool, "0a1b2c3d", 5, &hosts).unwrap();
        helper::write_request(&spool, "bbbbbbbb", 5, &hosts).unwrap();
        std::fs::write(marker_path(d.path(), "0a1b2c3d"), "").unwrap();
        std::fs::write(d.path().join("site-guard-x';y.on"), "").unwrap();
        end_in(d.path(), &spool);
        assert!(!helper::request_path(&spool, "0a1b2c3d").exists());
        assert!(!marker_path(d.path(), "0a1b2c3d").exists());
        // Another user's (or session's) request without our marker stays.
        assert!(helper::request_path(&spool, "bbbbbbbb").exists());
        assert!(d.path().join("site-guard-x';y.on").exists());
    }

    #[test]
    fn handover_uses_the_running_sessions_hosts() {
        let d = tempfile::TempDir::new().unwrap();
        let spool = d.path().join("spool");
        std::fs::create_dir(&spool).unwrap();
        std::fs::write(
            marker_path(d.path(), "0a1b2c3d"),
            "x.com\nwww.x.com\nbad host",
        )
        .unwrap();
        std::fs::write(marker_path(d.path(), "bbbbbbbb"), "").unwrap();
        handover(d.path(), &spool);
        let r = std::fs::read_to_string(helper::request_path(&spool, "0a1b2c3d")).unwrap();
        let r = helper::parse_request(&r).unwrap();
        assert_eq!(r.hosts, ["x.com", "www.x.com"]);
        assert_eq!(r.pid, std::process::id());
        assert!(!helper::request_path(&spool, "bbbbbbbb").exists());
    }

    #[test]
    fn cli_ignores_other_args() {
        assert_eq!(cli(&["heron".into()]), None);
        assert_eq!(cli(&["heron".into(), "--autostart".into()]), None);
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
