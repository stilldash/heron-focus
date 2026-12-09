//! macOS `ProcessControl` over NSWorkspace / NSRunningApplication.
//! Polite close only: `terminate()` then `hide()`; never force-terminates.
//!
//! Every call runs inside its own autorelease pool. These run on the core
//! loop's thread, which has no run loop to drain autoreleased objects, so
//! without a pool each 300 ms sweep leaked the whole running-apps array
//! (about 1 GB after six days).

use super::{CloseError, ProcessControl, RunningApp};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSRunningApplication, NSWorkspace};

/// Stateless: NSWorkspace is fetched on every call so this stays `Send`.
pub struct MacControl;

fn lookup(app: &RunningApp) -> Option<objc2::rc::Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid as i32)
}

impl ProcessControl for MacControl {
    fn running(&self) -> Vec<RunningApp> {
        autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace()
                .runningApplications()
                .iter()
                .filter_map(|a| {
                    let id = a.bundleIdentifier()?.to_string();
                    let name = a
                        .localizedName()
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| id.clone());
                    Some(RunningApp {
                        pid: u32::try_from(a.processIdentifier()).ok()?,
                        id,
                        name,
                    })
                })
                .collect()
        })
    }

    fn request_quit(&self, app: &RunningApp) -> Result<(), CloseError> {
        autoreleasepool(|_| {
            let Some(running) = lookup(app) else {
                return Err(CloseError::Gone);
            };
            if !running.terminate() && running.isTerminated() {
                return Err(CloseError::Gone);
            }
            Ok(())
        })
    }

    fn suppress(&self, app: &RunningApp) -> Result<(), CloseError> {
        autoreleasepool(|_| {
            let Some(running) = lookup(app) else {
                return Err(CloseError::Gone);
            };
            running.hide();
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocker::ProcessControl;
    use std::{process::Command, thread::sleep, time::Duration};

    fn calc(c: &MacControl) -> Option<crate::blocker::RunningApp> {
        c.running()
            .into_iter()
            .find(|a| a.id.eq_ignore_ascii_case("com.apple.calculator"))
    }

    #[test]
    #[ignore]
    fn quits_calculator() {
        Command::new("open")
            .args(["-a", "Calculator"])
            .status()
            .unwrap();
        sleep(Duration::from_millis(1500));
        let c = MacControl;
        let app = calc(&c).expect("calculator running");
        c.request_quit(&app).unwrap();
        sleep(Duration::from_secs(1));
        // NSWorkspace's running list only refreshes while a main run loop
        // spins (the Tauri app has one, a test process does not), so check
        // the process table instead.
        let alive = Command::new("pgrep")
            .args(["-x", "Calculator"])
            .status()
            .unwrap()
            .success();
        assert!(!alive, "Calculator still running after request_quit");
    }
}
