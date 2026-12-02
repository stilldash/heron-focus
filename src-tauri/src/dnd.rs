//! Do Not Disturb during focus (macOS only). An app can't switch Focus on
//! directly, so Heron runs its own shortcut, "Heron Focus", which turns Do
//! Not Disturb on for input `on` and off otherwise. Heron ships it signed and
//! the user adds it once. A Focus the user turned on themselves is never
//! touched: Heron only switches off what it switched on (the `dnd-owned`
//! flag), and a flag left by a crash is cleared at the next launch.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

use tauri::AppHandle;

pub const SHORTCUT_NAME: &str = "Heron Focus";
const OWNED_FILE: &str = "dnd-owned";
#[cfg(target_os = "macos")]
const SHORTCUT_FILE: &str = "Heron Focus.shortcut";
#[cfg(target_os = "macos")]
static SHORTCUT: &[u8] = include_bytes!("../resources/Heron Focus.shortcut");

pub fn supported() -> bool {
    cfg!(target_os = "macos")
}

/// The identifier of the shortcut named exactly "Heron Focus" in
/// `shortcuts list --show-identifiers` output ("Name (UUID)" per line).
pub fn parse_identifier(list: &str) -> Option<String> {
    list.lines().find_map(|l| {
        let rest = l
            .trim_end()
            .strip_prefix(SHORTCUT_NAME)?
            .strip_prefix(" (")?;
        let id = rest.strip_suffix(')')?;
        (!id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
            .then(|| id.to_string())
    })
}

/// Whether any Focus is on, from `~/Library/DoNotDisturb/DB/Assertions.json`.
pub fn focus_active(assertions_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(assertions_json)
        .ok()
        .and_then(|v| v.pointer("/data/0/storeAssertionRecords").cloned())
        .and_then(|r| r.as_array().map(|a| !a.is_empty()))
        .unwrap_or(false)
}

fn owned_flag(dir: &Path) -> PathBuf {
    dir.join(OWNED_FILE)
}

#[cfg(target_os = "macos")]
fn active_now() -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    let path = PathBuf::from(home).join("Library/DoNotDisturb/DB/Assertions.json");
    match std::fs::read_to_string(&path) {
        Ok(t) => focus_active(&t),
        Err(e) => {
            // No permission or no file: assume no Focus is on.
            eprintln!("heron: can't read Focus state: {e}");
            false
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn active_now() -> bool {
    false
}

/// The installed shortcut's identifier, or None. Blocking (~0.5 s).
pub fn installed_id() -> Option<String> {
    if !supported() {
        return None;
    }
    let out = std::process::Command::new("/usr/bin/shortcuts")
        .args(["list", "--show-identifiers"])
        .output()
        .ok()?;
    parse_identifier(&String::from_utf8_lossy(&out.stdout))
}

/// Show the system's "Add Shortcut" sheet for Heron's shortcut.
#[cfg(target_os = "macos")]
pub fn offer_install(dir: &Path) -> Result<(), String> {
    let file = dir.join(SHORTCUT_FILE);
    std::fs::write(&file, SHORTCUT).map_err(|e| e.to_string())?;
    let ok = std::process::Command::new("/usr/bin/open")
        .arg(&file)
        .status()
        .map_err(|e| e.to_string())?
        .success();
    if ok {
        Ok(())
    } else {
        Err("Couldn't open Shortcuts".into())
    }
}

#[cfg(not(target_os = "macos"))]
pub fn offer_install(_dir: &Path) -> Result<(), String> {
    Err("Do Not Disturb is available on macOS only".into())
}

fn run(dir: &Path, id: &str, on: bool) -> Result<(), String> {
    let input = dir.join("dnd-input.txt");
    std::fs::write(&input, if on { "on" } else { "off" }).map_err(|e| e.to_string())?;
    let out = std::process::Command::new("/usr/bin/shortcuts")
        .arg("run")
        .arg(id)
        .arg("-i")
        .arg(&input)
        .output()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&input);
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

enum Job {
    On(AppHandle, PathBuf),
    Off(PathBuf),
}

/// One worker runs the shortcut in order, so a quick start/stop can't leave
/// "on" running after "off".
fn worker() -> &'static Mutex<Sender<Job>> {
    static TX: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        std::thread::spawn(move || {
            for job in rx {
                match job {
                    Job::On(app, dir) => {
                        let res = match installed_id() {
                            Some(id) => run(&dir, &id, true),
                            None => {
                                // The user deleted the shortcut: stop trying.
                                turn_setting_off(&app);
                                Err("the Heron Focus shortcut is missing".to_string())
                            }
                        };
                        if let Err(e) = res {
                            eprintln!("heron: Do Not Disturb on failed: {e}");
                            let _ = std::fs::remove_file(owned_flag(&dir));
                            crate::toast::show(
                                &app,
                                "Do Not Disturb didn't turn on".to_string(),
                                false,
                            );
                        }
                    }
                    Job::Off(dir) => {
                        if let Some(id) = installed_id() {
                            if let Err(e) = run(&dir, &id, false) {
                                eprintln!("heron: Do Not Disturb off failed: {e}");
                            }
                        }
                    }
                }
            }
        });
        Mutex::new(tx)
    })
}

fn turn_setting_off(app: &AppHandle) {
    use tauri::Manager;
    let state = app.state::<crate::runtime::AppState>();
    let mut settings = state.settings.lock().unwrap();
    settings.dnd_during_focus = false;
    if let Err(e) = settings.save(&state.dir) {
        eprintln!("heron: saving settings: {e}");
    }
}

fn send(job: Job) {
    let _ = worker().lock().unwrap().send(job);
}

/// Session start. Leaves a Focus the user already has alone.
pub fn begin(app: &AppHandle, dir: &Path, enabled: bool) {
    if !enabled || !supported() || active_now() {
        return;
    }
    if std::fs::write(owned_flag(dir), "").is_ok() {
        send(Job::On(app.clone(), dir.to_path_buf()));
    }
}

/// Session end, by any path; also run at launch for a flag a crash left.
/// Switches off only what Heron switched on.
pub fn end(dir: &Path) {
    if std::fs::remove_file(owned_flag(dir)).is_ok() {
        send(Job::Off(dir.to_path_buf()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_identifier_picks_exact_name() {
        let list = "Heron Focus Old (AAAA)\nTake a Break (1234-AB)\nHeron Focus (CF369A34-43BA-450E-8BB1-0E81A3E1F4B5)\n";
        assert_eq!(
            parse_identifier(list).as_deref(),
            Some("CF369A34-43BA-450E-8BB1-0E81A3E1F4B5")
        );
        assert_eq!(parse_identifier("Take a Break (1234)\n"), None);
        assert_eq!(parse_identifier("Heron Focus (x; rm)\n"), None);
    }

    #[test]
    fn focus_active_reads_assertions() {
        let on = r#"{"data":[{"storeAssertionRecords":[{"assertionDetails":{"assertionDetailsModeIdentifier":"com.apple.focus.personal-time"}}]}]}"#;
        let off = r#"{"data":[{"storeInvalidationRequestRecords":[]}]}"#;
        let empty = r#"{"data":[{"storeAssertionRecords":[]}]}"#;
        assert!(focus_active(on));
        assert!(!focus_active(off));
        assert!(!focus_active(empty));
        assert!(!focus_active("not json"));
    }

    #[test]
    fn end_without_flag_does_nothing() {
        let d = tempfile::TempDir::new().unwrap();
        end(d.path());
        assert!(!owned_flag(d.path()).exists());
    }
}
