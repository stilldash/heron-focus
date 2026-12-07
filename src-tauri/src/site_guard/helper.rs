//! The site helper: a small privileged service installed once (one system
//! dialog at install time). Afterwards Heron, unprivileged, only writes a
//! request file into the helper's spool at session start and deletes it at
//! session end; the helper mirrors live requests into the hosts file.
//!
//! Request `<token>.req`: `pid <heron pid>`, then one `host <name>` per host
//! (already expanded by `sites::host_names`). The helper drops requests whose
//! PID is gone, keeps only valid host names, and can only ever add
//! `0.0.0.0` / `::` lines inside Heron's marked blocks.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Bump when the helper or its install changes; an older installed helper
/// is then installed again (one more dialog).
pub const VERSION: u32 = 1;

pub const MAC_DIR: &str = "/Library/Application Support/HeronFocus";
pub const MAC_LABEL: &str = "com.stilldash.heronfocus.helper";
pub const MAC_PLIST_PATH: &str = "/Library/LaunchDaemons/com.stilldash.heronfocus.helper.plist";

pub const LINUX_DIR: &str = "/var/lib/heron-focus";
pub const LINUX_UNIT_NAME: &str = "heron-focus-helper.service";
pub const LINUX_UNIT_PATH: &str = "/etc/systemd/system/heron-focus-helper.service";
/// Packages (`.deb`/`.rpm`) first, then the in-app install (AppImage).
pub const LINUX_HELPER_PATHS: [&str; 2] = [
    "/usr/lib/heron-focus/helper",
    "/usr/local/lib/heron-focus/helper",
];

pub const WIN_TASK: &str = "HeronFocus Helper";

pub fn windows_data_root() -> PathBuf {
    let root = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    PathBuf::from(root).join("HeronFocus")
}

/// Root-owned folder holding the spool and the installed `version`.
pub fn data_root() -> PathBuf {
    if cfg!(target_os = "windows") {
        windows_data_root()
    } else if cfg!(target_os = "macos") {
        PathBuf::from(MAC_DIR)
    } else {
        PathBuf::from(LINUX_DIR)
    }
}

pub fn spool_dir() -> PathBuf {
    data_root().join("requests")
}

pub fn version_file() -> PathBuf {
    data_root().join("version")
}

/// The version recorded by an install, if any.
pub fn installed_version(version_file: &Path) -> Option<u32> {
    std::fs::read_to_string(version_file)
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Installed and at least as new as this build's helper.
pub fn installed() -> bool {
    installed_version(&version_file()).is_some_and(|v| v >= VERSION)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub pid: u32,
    pub hosts: Vec<String>,
}

pub fn render_request(pid: u32, hosts: &[String]) -> String {
    let mut s = format!("pid {pid}\n");
    for h in hosts {
        s.push_str(&format!("host {h}\n"));
    }
    s
}

/// The helper's reading of a request: the first line must be `pid N`
/// (N ≥ 2, no leading zero); `host` lines with an invalid or repeated name
/// and any other lines are ignored. Trailing `\r` is tolerated.
pub fn parse_request(text: &str) -> Option<Request> {
    let mut lines = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
    let digits = lines.next()?.strip_prefix("pid ")?;
    if digits.is_empty()
        || digits.len() > 10
        || digits.starts_with('0')
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let pid: u32 = digits.parse().ok().filter(|p| *p >= 2)?;
    let mut hosts: Vec<String> = Vec::new();
    for l in lines {
        if let Some(h) = l.strip_prefix("host ") {
            if crate::sites::valid_host(h) && !hosts.iter().any(|x| x == h) {
                hosts.push(h.to_string());
            }
        }
    }
    Some(Request { pid, hosts })
}

pub fn request_path(spool: &Path, token: &str) -> PathBuf {
    spool.join(format!("{token}.req"))
}

/// Write the request atomically: a temp file in the spool, then rename, so
/// the helper never reads half of it.
pub fn write_request(spool: &Path, token: &str, pid: u32, hosts: &[String]) -> std::io::Result<()> {
    let tmp = spool.join(format!("{token}.tmp"));
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let res = f
        .write_all(render_request(pid, hosts).as_bytes())
        .and_then(|_| f.sync_all())
        .and_then(|_| std::fs::rename(&tmp, request_path(spool, token)));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

pub fn remove_request(spool: &Path, token: &str) {
    let _ = std::fs::remove_file(request_path(spool, token));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn v(h: &[&str]) -> Vec<String> {
        h.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn request_roundtrip() {
        let hosts = v(&["x.com", "www.x.com", "m.x.com"]);
        let text = render_request(4242, &hosts);
        assert_eq!(text, "pid 4242\nhost x.com\nhost www.x.com\nhost m.x.com\n");
        assert_eq!(parse_request(&text), Some(Request { pid: 4242, hosts }));
    }

    #[test]
    fn parse_request_is_strict() {
        for bad in [
            "",
            "pid\n",
            "pid 0\n",
            "pid 1\n",
            "pid 012\n",
            "pid -5\n",
            "pid 12a\n",
            "pid 99999999999\n",
            "pid 4294967296\n",
            " pid 5\n",
            "host x.com\npid 5\n",
            "pid  5\n",
        ] {
            assert_eq!(parse_request(bad), None, "{bad:?}");
        }
        assert_eq!(parse_request("pid 4294967295").unwrap().pid, u32::MAX);
        let r = parse_request(
            "pid 77\r\nhost x.com\r\nhost X.com\nhost x.com\nhost a;b.com\n0.0.0.0 evil.com\nhost  y.com\nhost y.com \nhost -y.com\nhost ok.org\n",
        )
        .unwrap();
        assert_eq!(
            r,
            Request {
                pid: 77,
                hosts: v(&["x.com", "ok.org"])
            }
        );
    }

    #[test]
    fn write_and_remove_request() {
        let d = TempDir::new().unwrap();
        let hosts = v(&["x.com"]);
        write_request(d.path(), "0a1b2c3d", 9, &hosts).unwrap();
        let p = request_path(d.path(), "0a1b2c3d");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "pid 9\nhost x.com\n");
        // A stale temp from a crash doesn't block the next write.
        std::fs::write(d.path().join("0a1b2c3d.tmp"), "junk").unwrap();
        write_request(d.path(), "0a1b2c3d", 10, &hosts).unwrap();
        assert_eq!(
            parse_request(&std::fs::read_to_string(&p).unwrap())
                .unwrap()
                .pid,
            10
        );
        let names: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names.len(), 1);
        remove_request(d.path(), "0a1b2c3d");
        assert!(!p.exists());
        remove_request(d.path(), "0a1b2c3d");
    }

    #[test]
    fn write_request_fails_without_spool() {
        let d = TempDir::new().unwrap();
        assert!(write_request(&d.path().join("missing"), "0a1b2c3d", 9, &v(&["x.com"])).is_err());
    }

    #[test]
    fn installed_version_reads_file() {
        let d = TempDir::new().unwrap();
        let f = d.path().join("version");
        assert_eq!(installed_version(&f), None);
        std::fs::write(&f, format!("{VERSION}\n")).unwrap();
        assert_eq!(installed_version(&f), Some(VERSION));
        std::fs::write(&f, "junk").unwrap();
        assert_eq!(installed_version(&f), None);
    }
}
