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

/// `%ProgramData%\\HeronFocus`, resolved with `SHGetKnownFolderPath`, never
/// from an environment variable the user controls.
#[cfg(target_os = "windows")]
pub fn windows_data_root() -> PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let root = unsafe {
        match SHGetKnownFolderPath(&FOLDERID_ProgramData, KF_FLAG_DEFAULT, None) {
            Ok(p) => {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            }
            Err(_) => None,
        }
    };
    PathBuf::from(root.unwrap_or_else(|| "C:\\ProgramData".into())).join("HeronFocus")
}

#[cfg(not(target_os = "windows"))]
pub fn windows_data_root() -> PathBuf {
    PathBuf::from("C:\\ProgramData\\HeronFocus")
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
    current(installed_version(&version_file()))
}

pub fn current(version: Option<u32>) -> bool {
    version.is_some_and(|v| v >= VERSION)
}

/// Can the helper run here? Linux needs systemd; elsewhere always.
pub fn supported() -> bool {
    !cfg!(target_os = "linux") || Path::new("/run/systemd/system").is_dir()
}

/// Whether Settings should offer "Allow…": supported, and not installed or
/// older than this build's helper.
pub fn offer_install() -> bool {
    supported() && !installed()
}

/// How a session blocks sites.
#[derive(Debug, PartialEq)]
pub enum Route {
    /// A request for the helper. Any installed helper, even an older one,
    /// since the request format is stable: running the per-session watcher
    /// next to a helper would have the helper strip the watcher's block.
    Helper,
    /// No helper at all: the elevated watcher, one dialog per session.
    Watcher,
}

pub fn route(installed_version: Option<u32>) -> Route {
    if installed_version.is_some() {
        Route::Helper
    } else {
        Route::Watcher
    }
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

/// A file op that may briefly fail on Windows while the helper reads the
/// file: retried for about a second.
fn retry<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut last = None;
    for i in 0..10 {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(e),
            Err(e) => last = Some(e),
        }
        if i < 9 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("retry")))
}

/// Write the request atomically: a temp file in the spool, then rename, so
/// the helper never reads half of it. Owner-only (0600 on unix): the helper
/// runs as root and other users have no business reading it.
pub fn write_request(spool: &Path, token: &str, pid: u32, hosts: &[String]) -> std::io::Result<()> {
    let tmp = spool.join(format!("{token}.tmp"));
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let written = opts.open(&tmp).and_then(|mut f| {
        f.write_all(render_request(pid, hosts).as_bytes())?;
        f.sync_all()
    });
    let res = written.and_then(|_| retry(|| std::fs::rename(&tmp, request_path(spool, token))));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Delete a request; `false` if it is still there after retrying.
pub fn remove_request(spool: &Path, token: &str) -> bool {
    let p = request_path(spool, token);
    match retry(|| std::fs::remove_file(&p)) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            eprintln!("heron: site helper request not removed: {e}");
            false
        }
    }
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
        assert!(remove_request(d.path(), "0a1b2c3d"));
        assert!(!p.exists());
        assert!(remove_request(d.path(), "0a1b2c3d"));
    }

    #[cfg(unix)]
    #[test]
    fn request_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = TempDir::new().unwrap();
        write_request(d.path(), "0a1b2c3d", 9, &v(&["x.com"])).unwrap();
        let mode = std::fs::metadata(request_path(d.path(), "0a1b2c3d"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn any_installed_helper_is_used_never_the_watcher() {
        assert_eq!(route(None), Route::Watcher);
        assert_eq!(route(Some(VERSION)), Route::Helper);
        // An older helper (after an app update) still gets the request.
        assert_eq!(route(Some(0)), Route::Helper);
        assert!(!current(Some(0)) && current(Some(VERSION)) && !current(None));
    }

    #[test]
    fn remove_request_missing_is_fine() {
        let d = TempDir::new().unwrap();
        assert!(remove_request(d.path(), "0a1b2c3d"));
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
