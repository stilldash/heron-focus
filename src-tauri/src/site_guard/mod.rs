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
